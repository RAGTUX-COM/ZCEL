//! Shapes made and changed. A shape is its element in the drawing part, so
//! a change is made to the element, where it says what changes and nowhere
//! else, and the shape read from it again: what zcel does not model stays
//! as the file had it, and what is drawn is what is saved.

use zcel_core::shape::color::{ColorBase, ColorChange, ShapeColor};
use zcel_core::shape::line::{Compound, Head, HeadKind};
use zcel_core::shape::mark::{Cap, Join};
use zcel_core::shape::text::{TextAlign, TextAnchor, TextWay};
use zcel_core::shape::{Fill, Gradient, GradientWay, Object, ObjectKind, Place};
use zcel_core::theme::ThemeEffects;

use super::adjust::LAYER_ID;
use super::tree::{Element, Item};
use super::*;

pub use super::adjust::{Adjusting, ImageBefore, adjusting, image_before, restoring};
pub use super::looks::{
    Look, TRANSFORMS, Transform, effects_of, glows, look as look_called, picture_styles,
    reflections, shadows, soft_edges, text_reflections, text_shadows, wordart_styles,
};

/// A change to a shape. The looks are given to every shape of a group.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeEdit {
    /// The colour inside it, or none.
    Fill(Option<ShapeColor>),
    /// The colour of its line, or no line.
    Line(Option<ShapeColor>),
    /// What is inside it, in any of the ways [`Fill`] has but a picture
    /// and the fill of its group, which leave it as it is.
    FillWith(Fill),
    /// What its line is painted with, as [`Self::FillWith`].
    LineWith(Fill),
    /// In points.
    LineWidth(f64),
    LineCompound(Compound),
    LineCap(Cap),
    LineJoin(Join),
    /// What the line has at its start or (`end`) at its end.
    LineHead {
        end: bool,
        head: Option<Head>,
    },
    /// By DrawingML's name (`sysDash`).
    LineDash(&'static str),
    /// By DrawingML's names (`triangle`), `None` for no head: at the line's
    /// start and at its end.
    Heads(Option<&'static str>, Option<&'static str>),
    /// One of the theme's looks, in the place of what the shape says of its
    /// fill, its line and its text's colour.
    Style(ThemeStyle),
    /// Another of the preset shapes.
    Geometry(String),
    /// Adjustments by name.
    Adjust(Vec<(String, f64)>),
    /// Degrees clockwise, from upright.
    Turn(f64),
    FlipAcross,
    FlipDown,
    /// All of the text, a paragraph to a line; what stays keeps its look.
    Text(String),
    /// The text of one shape of a group, by its place among the objects in
    /// it with the group itself first, as [`Object::visit`] sees them.
    TextOf(usize, String),
    Letters(LetterEdit),
    /// A style of the WordArt gallery for its letters, or none: their
    /// fill, outline, effects and weight, their font and size kept.
    WordArt(Option<Look>),
    Align(TextAlign),
    Anchor(TextAnchor),
    /// How the text lies in the shape.
    Body(BodyEdit),
    /// How much is cut off a picture on the left, at the top, on the right
    /// and at the bottom, as shares of the image; below 0 it is given room.
    Crop([f64; 4]),
    Recolor(Recolor),
    /// How much lighter a picture is, and with how much more contrast, as
    /// it is drawn (`a:lum`): shares from -1 to 1. Excel 365's Corrections
    /// make the image anew instead: [`adjusting`].
    Light {
        bright: f64,
        contrast: f64,
    },
    /// The colour of a picture that is clear.
    Clear(Option<u32>),
    /// How much shows through a picture, as a share.
    Transparency(f64),
    /// A picture style, or an effect in the place of one of its kind.
    Look(Look),
    /// One of the numbers of an effect, which is made as Excel makes it
    /// when there is none of its kind.
    Effect(EffectKind, EffectPart, f64),
    EffectColor(EffectKind, ShapeColor),
    /// None of a kind of effect.
    NoEffect(EffectKind),
    /// Takes off a picture what was done to it, but for its size, its crop
    /// and how it is turned.
    Reset,
}

/// What Color > Recolor makes of a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Recolor {
    None,
    Grayscale,
    Sepia,
    Washout,
    /// White from a share of white's light on, black below it.
    BlackAndWhite(f64),
    /// From black to a colour of the theme, by its number.
    Dark(u8),
    /// From a colour of the theme to white.
    Light(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Shadow,
    Reflection,
    Glow,
    SoftEdges,
}

/// A number of an effect. An effect without one stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectPart {
    /// A share.
    Transparency,
    /// A share of the shape for a shadow and a reflection, points for a
    /// glow and soft edges.
    Size,
    /// In points.
    Blur,
    /// In degrees, clockwise from the right.
    Angle,
    /// In points.
    Distance,
}

/// A change to how a shape's text lies in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyEdit {
    /// Where it is, and whether it is centred across as one block.
    Place(TextAnchor, bool),
    Way(TextWay),
    /// Whether the shape is made as high as its text.
    Grow(bool),
    /// Whether text that does not fit shows outside the shape.
    Overflow(bool),
    /// Between a side (left, top, right, bottom) and the text, in EMU.
    Margin(usize, i64),
    Wrap(bool),
    /// The transform of the text by DrawingML's name (`textArchUp`), or
    /// none.
    Warp(Option<&'static str>),
}

/// A change to the look of a shape's text.
#[derive(Debug, Clone, PartialEq)]
pub enum LetterEdit {
    Bold(bool),
    Italic(bool),
    Underline(bool),
    /// In points.
    Size(f64),
    /// `None` for the colour the shape's style gives.
    Color(Option<ShapeColor>),
    /// What the letters are painted with, as [`ShapeEdit::FillWith`].
    Fill(Fill),
    /// What their outline is painted with.
    Line(Fill),
    /// The width of the outline, in points.
    LineWidth(f64),
    /// By DrawingML's name.
    LineDash(&'static str),
    Family(String),
    /// An effect of the Text Effects menu in the place of one of its kind.
    Look(Look),
    /// As [`ShapeEdit::Effect`], [`ShapeEdit::EffectColor`] and
    /// [`ShapeEdit::NoEffect`] do to a shape's.
    Effect(EffectKind, EffectPart, f64),
    EffectColor(EffectKind, ShapeColor),
    NoEffect(EffectKind),
}

/// A look of the theme: which of its lines, fills and effects, the colour
/// they are in, and the colour of the text.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeStyle {
    pub line: (u32, ShapeColor),
    pub fill: (u32, ShapeColor),
    pub effect: u32,
    pub text: ShapeColor,
}

/// A shape to make.
#[derive(Debug, Clone)]
pub struct NewShape<'a> {
    /// The preset's name, `rect` for a text box.
    pub preset: &'a str,
    pub name: String,
    pub text_box: bool,
    /// Whether arrowheads are at the start and at the end of a line.
    pub heads: (bool, bool),
    pub flips: (bool, bool),
    pub anchor: Anchor,
    /// Left, top, width and height on the sheet, in EMU.
    pub at: [i64; 4],
}

const FILLS: &[&str] = &[
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];
/// What an element may hold, in the order the schema has it; the names
/// between bars are ways of saying the same thing.
pub(super) const LOOK: &[&[&str]] = &[
    &["xfrm"],
    &["custGeom", "prstGeom"],
    FILLS,
    &["ln"],
    &["effectLst", "effectDag"],
    &["scene3d"],
    &["sp3d"],
    &["extLst"],
];
pub(super) const LINE: &[&[&str]] = &[
    FILLS,
    &["prstDash", "custDash"],
    &["round", "bevel", "miter"],
    &["headEnd"],
    &["tailEnd"],
    &["extLst"],
];
const LETTERS: &[&[&str]] = &[
    &["ln"],
    FILLS,
    &["effectLst", "effectDag"],
    &["highlight"],
    &["uLnTx", "uLn"],
    &["uFillTx", "uFill"],
    &["latin"],
    &["ea"],
    &["cs"],
    &["sym"],
    &["hlinkClick"],
    &["hlinkMouseOver"],
    &["rtl"],
    &["extLst"],
];
const SHAPE: &[&[&str]] = &[
    &["nvSpPr", "nvCxnSpPr", "nvPicPr", "nvGrpSpPr"],
    &["blipFill"],
    &["spPr"],
    &["style"],
    &["txBody"],
];

const PICTURE: &[&[&str]] = &[&["nvPicPr"], &["blipFill"], &["spPr"], &["style"]];
const IMAGE_FILL: &[&[&str]] = &[&["blip"], &["srcRect"], &["tile", "stretch"]];
/// What is done to an image, each in one of its ways.
const BLIP: &[&[&str]] = &[
    &["clrChange"],
    &["grayscl", "biLevel", "duotone"],
    &["lum"],
    &["alphaModFix"],
    &["extLst"],
];
/// What taking WordArt off writes.
const NO_WORDART: &str = r#"<a:rPr b="0" cap="none" spc="0"><a:ln><a:noFill/></a:ln><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:effectLst/></a:rPr>"#;
const EFFECTS: &[&[&str]] = &[
    &["blur"],
    &["fillOverlay"],
    &["glow"],
    &["innerShdw", "outerShdw", "prstShdw"],
    &["reflection"],
    &["softEdge"],
];

/// Whether a preset is a line, which joins two points and has no inside.
pub fn is_line(preset: &str) -> bool {
    preset == "line" || preset.contains("Connector") && !preset.starts_with("flowChart")
}

/// A shape made as Excel makes it: filled and outlined in the theme's first
/// accent, or a text box.
pub fn new_shape(new: &NewShape<'_>) -> Drawing {
    made(new, None)
}

/// WordArt made as Excel makes it: a box with nothing around it, as large
/// as its words, in one of the gallery's styles.
pub fn new_wordart(new: &NewShape<'_>, style: &Look) -> Drawing {
    made(new, Some(style))
}

fn made(new: &NewShape<'_>, wordart: Option<&Look>) -> Drawing {
    let mut drawing = Drawing {
        id: zcel_core::DrawingId(0),
        name: new.name.clone(),
        description: None,
        hidden: false,
        decorative: false,
        rules: Rules::default(),
        anchor: new.anchor,
        kind: DrawingKind::Other("sp".into()),
        source: None,
        carried: None,
        moved_from: None,
    };
    let (open, corners, close, _) = anchor_parts(&drawing);
    // Excel says nothing of a shape that moves and sizes with cells.
    let open = open.replace(r#" editAs="twoCell""#, "");
    let [x, y, w, h] = new.at;
    let flip = |on: bool, key: &str| match on {
        true => format!(r#" {key}="1""#),
        false => String::new(),
    };
    let xfrm = format!(
        r#"<a:xfrm{}{}><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#,
        flip(new.flips.0, "flipH"),
        flip(new.flips.1, "flipV"),
    );
    let geometry = format!(
        r#"<a:prstGeom prst="{}"><a:avLst/></a:prstGeom>"#,
        escape(new.preset)
    );
    let name = names(&drawing);
    let accent = |tag: &str, idx: u32, inner: &str| {
        format!(
            r#"<a:{tag} idx="{idx}"><a:schemeClr val="accent1">{inner}</a:schemeClr></a:{tag}>"#
        )
    };
    let font =
        |color: &str| format!(r#"<a:fontRef idx="minor"><a:schemeClr val="{color}"/></a:fontRef>"#);
    let body = |props: &str| {
        format!(
            r#"<xdr:txBody><a:bodyPr {props}/><a:lstStyle/><a:p><a:pPr algn="l"/><a:endParaRPr lang="en-US" sz="1100"/></a:p></xdr:txBody>"#
        )
    };
    let object = if let Some(style) = wordart {
        let (letters, solid) = wordart_parts(style.xml);
        let letters = letters.map_or_else(String::new, |mut props| {
            let own = std::mem::take(&mut props.tag.attrs);
            props = props.with("lang", "en-US").with("sz", "5400");
            props.tag.attrs.extend(own);
            props.to_xml()
        });
        let solid: String = solid.iter().map(Element::to_xml).collect();
        format!(
            r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" {name}/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{xfrm}{geometry}<a:noFill/></xdr:spPr><xdr:txBody><a:bodyPr wrap="none" lIns="91440" tIns="45720" rIns="91440" bIns="45720"><a:spAutoFit/>{solid}</a:bodyPr><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r>{letters}<a:t>Your text here</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#
        )
    } else if is_line(new.preset) {
        let head = |on: bool, tag: &str| match on {
            true => format!(r#"<a:{tag} type="triangle"/>"#),
            false => String::new(),
        };
        let heads = head(new.heads.0, "headEnd") + &head(new.heads.1, "tailEnd");
        let line = match heads.is_empty() {
            true => String::new(),
            false => format!("<a:ln>{heads}</a:ln>"),
        };
        format!(
            r#"<xdr:cxnSp macro=""><xdr:nvCxnSpPr><xdr:cNvPr id="2" {name}/><xdr:cNvCxnSpPr/></xdr:nvCxnSpPr><xdr:spPr>{xfrm}{geometry}{line}</xdr:spPr><xdr:style>{}{}{}{}</xdr:style></xdr:cxnSp>"#,
            accent("lnRef", 1, ""),
            accent("fillRef", 0, ""),
            accent("effectRef", 0, ""),
            font("tx1"),
        )
    } else if new.text_box {
        let none =
            |tag: &str| format!(r#"<a:{tag} idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:{tag}>"#);
        format!(
            r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" {name}/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr>{xfrm}{geometry}<a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:ln w="9525" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"><a:shade val="50000"/></a:schemeClr></a:solidFill></a:ln></xdr:spPr><xdr:style>{}{}{}{}</xdr:style>{}</xdr:sp>"#,
            none("lnRef"),
            none("fillRef"),
            none("effectRef"),
            font("dk1"),
            body(r#"vertOverflow="clip" horzOverflow="clip" wrap="square" rtlCol="0" anchor="t""#),
        )
    } else {
        format!(
            r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" {name}/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{xfrm}{geometry}</xdr:spPr><xdr:style>{}{}{}{}</xdr:style>{}</xdr:sp>"#,
            accent("lnRef", 2, r#"<a:shade val="15000"/>"#),
            accent("fillRef", 1, ""),
            accent("effectRef", 0, ""),
            font("lt1"),
            body(r#"vertOverflow="clip" horzOverflow="clip" rtlCol="0" anchor="t""#),
        )
    };
    let xml = format!("{open}{corners}{object}<xdr:clientData/>{close}");
    if let Some(object) = super::super::shapes::read(&xml, &mut |_| None) {
        drawing.kind = DrawingKind::Shape(Arc::new(object));
    }
    drawing.source = Some((xml.into(), new.anchor));
    drawing.carried = Some(Arc::new(Carried::default()));
    drawing
}

/// `drawing`, a shape or a group of them, with `edits` made in turn; `None`
/// for a drawing they cannot be made to. The theme is a new book's:
/// [`edited_in`] for another.
pub fn edited(drawing: &Drawing, edits: &[ShapeEdit]) -> Option<Drawing> {
    edited_in(drawing, edits, &ThemeEffects::default())
}

/// `drawing` with the effects its style takes from the theme's `effects`
/// written into its own list, as the first change to them has it.
pub fn with_own_effects(drawing: &Drawing, effects: &ThemeEffects) -> Option<Drawing> {
    let own = |object: &mut Element| {
        if let Some(list) = theme_effects(object, effects) {
            look(object).put(list, LOOK);
        }
    };
    changed(drawing, &|root| objects(root).into_iter().for_each(own))
}

/// As [`edited`], in a book whose theme has `effects`.
pub fn edited_in(
    drawing: &Drawing,
    edits: &[ShapeEdit],
    effects: &ThemeEffects,
) -> Option<Drawing> {
    changed(drawing, &|root| {
        for edit in edits {
            for object in objects(root) {
                change(object, edit, effects);
            }
        }
        if edits
            .iter()
            .any(|e| matches!(e, ShapeEdit::Text(_) | ShapeEdit::TextOf(..)))
        {
            super::retype::wrap_equations(root);
            super::retype::refresh_fallbacks(root);
        }
    })
}

fn changed(drawing: &Drawing, change: &dyn Fn(&mut Element)) -> Option<Drawing> {
    let drawing = &with_element(drawing)?;
    let (Some(object), Some((xml, was))) = (drawing.kind.object(), &drawing.source) else {
        return None;
    };
    let mut root = Element::parse(&with_links(xml, object))?;
    change(&mut root);
    let xml = root.to_xml();
    let mut object = super::super::shapes::read(&xml, &mut |id| image_of(object, id))?;
    object.hidden = drawing.hidden;
    object.name.clone_from(&drawing.name);
    let kind = match &drawing.kind {
        DrawingKind::Picture(_) => {
            object.picture()?;
            object.name.clear();
            DrawingKind::Picture(Arc::new(object))
        }
        _ => DrawingKind::Shape(Arc::new(object)),
    };
    Some(Drawing {
        kind,
        source: Some((xml.into(), *was)),
        ..drawing.clone()
    })
}

/// `drawing` with an element to change. A picture put in since the file
/// was opened has none until then.
pub(super) fn with_element(drawing: &Drawing) -> Option<Drawing> {
    let mut out = drawing.clone();
    if let (DrawingKind::Picture(_), None) = (&drawing.kind, &drawing.source) {
        let picture = drawing.kind.image()?;
        out.source = Some((picture_xml(drawing, "rId1", 2).into(), drawing.anchor));
        out.carried = Some(Arc::new(carrying(picture)));
    }
    Some(out)
}

/// What an element naming only `picture`, as `rId1`, carries.
fn carrying(picture: &Picture) -> Carried {
    Carried {
        rels: vec![CarriedRel {
            id: "rId1".to_owned(),
            kind: IMAGE_REL.to_owned(),
            target: CarriedTarget::Part(0),
        }],
        parts: vec![CarriedPart {
            name: format!("xl/media/image1.{}", picture.format.extension()),
            content_type: Some(picture.format.mime().to_owned()),
            bytes: picture.bytes.clone(),
            rels: Vec::new(),
        }],
    }
}

/// `drawing`, a picture on `sheet` of `book`, showing `picture` instead,
/// with all else as it was. `package` is the file the book was read from.
pub fn with_image(
    book: &Book,
    sheet: zcel_core::SheetId,
    drawing: &Drawing,
    package: Option<&[u8]>,
    picture: Arc<Picture>,
) -> Option<Drawing> {
    drawing.kind.image()?;
    // What its element names comes along, but for the image.
    let copy = with_element(&copies::copied(book, sheet, drawing, package)?)?;
    let (Some((xml, was)), Some(carried)) = (&copy.source, &copy.carried) else {
        return None;
    };
    showing(Element::parse(xml)?, drawing, *was, carried, picture, None)
}

/// `drawing`, a picture whose element is `root` and which `carried` goes
/// with, showing `picture`. `made` is the list of the effects that image
/// was made with, `a14:imgProps`, and the image it was made from.
pub(super) fn showing(
    mut root: Element,
    drawing: &Drawing,
    was: Anchor,
    carried: &Carried,
    picture: Arc<Picture>,
    made: Option<(Element, &CarriedPart)>,
) -> Option<Drawing> {
    let (list, layer) = made.unzip();
    for object in objects(&mut root) {
        let blip = blip(object);
        // The image a link or an effect of Excel's would make again, and
        // the drawing the old image was made from.
        blip.tag.attrs.retain(|(key, _)| local(key) != "link");
        blip.tag.attrs.retain(|(key, _)| local(key) != "embed");
        blip.tag.set("xmlns:r", R_NS);
        blip.tag.set("r:embed", "zcelImage");
        if let Some(list) = blip.child_mut("extLst") {
            list.items.retain(|item| {
                item.element()
                    .is_none_or(|ext| relationship_ids(&ext.to_xml()).is_empty())
            });
            if list.items.is_empty() {
                blip.remove(&["extLst"]);
            }
        }
        if let Some(props) = &list {
            let ext = Element::new("a:ext")
                .with("uri", "{BEBA8EAE-BF5A-486C-A8C5-ECC9F3942E4B}")
                .holding(props.clone());
            let all = blip.child_or("a:extLst", BLIP);
            all.items.insert(0, Item::Element(ext));
        }
    }
    let xml = root.to_xml();
    let named = relationship_ids(&xml);
    let mut rels: Vec<CarriedRel> = carried
        .rels
        .iter()
        .filter(|r| named.contains(&r.id) && !matches!(&*r.id, "zcelImage" | LAYER_ID))
        .cloned()
        .collect();
    // What only the old image went with is let go.
    let mut parts = match rels.is_empty() {
        true => Vec::new(),
        false => carried.parts.clone(),
    };
    let image = carrying(&picture).parts.remove(0);
    let new = [
        Some(("zcelImage", IMAGE_REL, image)),
        layer.map(|part| (LAYER_ID, HD_PHOTO_REL, part.clone())),
    ];
    for (id, kind, part) in new.into_iter().flatten() {
        rels.push(CarriedRel {
            id: id.to_owned(),
            kind: kind.to_owned(),
            target: CarriedTarget::Part(parts.len()),
        });
        parts.push(part);
    }
    let mut object =
        super::super::shapes::read(&xml, &mut |id| (id == "zcelImage").then(|| picture.clone()))?;
    object.picture()?;
    object.hidden = drawing.hidden;
    object.name.clear();
    Some(Drawing {
        kind: DrawingKind::Picture(Arc::new(object)),
        source: Some((xml.into(), was)),
        carried: Some(Arc::new(Carried { rels, parts })),
        ..drawing.clone()
    })
}

/// The image a fill in `object` takes by the relationship `id`.
fn image_of(object: &Object, id: &str) -> Option<Arc<Picture>> {
    let mut found = None;
    let mut see = |fill: &Option<Fill>| {
        if let Some(Fill::Picture(fill)) = fill
            && &*fill.rel == id
        {
            found = Some(fill.picture.clone());
        }
    };
    object.visit(&mut |o| match &o.kind {
        ObjectKind::Shape(shape) => see(&shape.fill),
        ObjectKind::Group { fill, .. } => see(fill),
        ObjectKind::Unknown(_) => {}
    });
    found
}

/// Makes an anchor say what may be done with its object, as Excel does:
/// what is not said is as [`Rules::default`] has it.
pub(super) fn set_rules(anchor: &mut Element, rules: Rules) {
    fn client(element: &mut Element, rules: Rules) {
        for child in element.items.iter_mut().filter_map(Item::element_mut) {
            match child.name() {
                "clientData" => {
                    for (key, on) in [
                        ("fLocksWithSheet", rules.locked),
                        ("fPrintsWithSheet", rules.prints),
                    ] {
                        match on {
                            true => child.tag.remove(key),
                            false => child.tag.set(key, "0"),
                        }
                    }
                }
                name if OBJECTS.contains(&name) => {}
                _ => client(child, rules),
            }
        }
    }
    client(anchor, rules);
    for object in objects(anchor) {
        if object.name() == "sp" {
            match rules.text_locked {
                true => object.tag.remove("fLocksText"),
                false => object.tag.set("fLocksText", "0"),
            }
        }
        let (own, part, locks) = match object.name() {
            "sp" => ("nvSpPr", "xdr:cNvSpPr", "a:spLocks"),
            "pic" => ("nvPicPr", "xdr:cNvPicPr", "a:picLocks"),
            "cxnSp" => ("nvCxnSpPr", "xdr:cNvCxnSpPr", "a:cxnSpLocks"),
            "grpSp" => ("nvGrpSpPr", "xdr:cNvGrpSpPr", "a:grpSpLocks"),
            "graphicFrame" => (
                "nvGraphicFramePr",
                "xdr:cNvGraphicFramePr",
                "a:graphicFrameLocks",
            ),
            _ => continue,
        };
        let Some(own) = object.child_mut(own) else {
            continue;
        };
        let part = own.child_or(part, &[&["cNvPr"], &[local(part)]]);
        let said = part
            .child(local(locks))
            .and_then(|l| l.tag.get("noChangeAspect"))
            .is_some_and(|v| v == "1" || v == "true");
        if said == rules.keeps_ratio {
            continue;
        }
        let order: &[&[&str]] = &[&[local(locks)]];
        let element = part.child_or(locks, order);
        if rules.keeps_ratio {
            element.tag.set("noChangeAspect", "1");
        } else {
            element.tag.remove("noChangeAspect");
            if element.tag.attrs.is_empty() && element.items.is_empty() {
                part.remove(&[local(locks)]);
            }
        }
    }
}

const OBJECTS: [&str; 6] = ["sp", "cxnSp", "pic", "grpSp", "graphicFrame", "contentPart"];

/// The objects an anchor holds: one, or one in each way a wrapped one is
/// written.
pub(super) fn objects(anchor: &mut Element) -> Vec<&mut Element> {
    let mut out = Vec::new();
    for item in &mut anchor.items {
        let Item::Element(child) = item else { continue };
        match child.name() {
            name if OBJECTS.contains(&name) => out.push(child),
            "AlternateContent" | "Choice" | "Fallback" | "twoCellAnchor" | "oneCellAnchor"
            | "absoluteAnchor" => out.extend(objects(child)),
            _ => {}
        }
    }
    out
}

/// The object `left` places after `object`, which is before its members.
fn member<'a>(object: &'a mut Element, left: &mut usize) -> Option<&'a mut Element> {
    if *left == 0 {
        return Some(object);
    }
    *left -= 1;
    if object.name() != "grpSp" {
        return None;
    }
    objects(object).into_iter().find_map(|o| member(o, left))
}

fn change(object: &mut Element, edit: &ShapeEdit, effects: &ThemeEffects) {
    // What is one object's goes to it, a look to all in a group.
    let own = matches!(
        edit,
        ShapeEdit::Turn(_)
            | ShapeEdit::FlipAcross
            | ShapeEdit::FlipDown
            | ShapeEdit::Adjust(_)
            | ShapeEdit::Text(_)
            | ShapeEdit::TextOf(..)
    );
    if let ShapeEdit::TextOf(n, text) = edit {
        if let Some(member) = member(object, &mut { *n }) {
            change(member, &ShapeEdit::Text(text.clone()), effects);
        }
        return;
    }
    if object.name() == "grpSp" && !own {
        for member in objects(object) {
            change(member, edit, effects);
        }
        return;
    }
    let is_shape = object.name() == "sp";
    let is_picture = object.name() == "pic";
    match edit {
        ShapeEdit::Fill(color) if is_shape => {
            look(object).put(paint(color.as_ref()), LOOK);
        }
        ShapeEdit::Line(color) => {
            line(object).put(paint(color.as_ref()), LINE);
        }
        ShapeEdit::FillWith(fill) if is_shape || is_picture => {
            if let Some(fill) = fill_xml(fill) {
                look(object).put(fill, LOOK);
            }
        }
        ShapeEdit::LineWith(fill) => {
            if let Some(fill) = fill_xml(fill) {
                line(object).put(fill, LINE);
            }
        }
        // A picture has no style its line could take a colour from.
        ShapeEdit::LineWidth(_)
        | ShapeEdit::LineDash(_)
        | ShapeEdit::LineCompound(_)
        | ShapeEdit::LineCap(_)
        | ShapeEdit::LineJoin(_)
            if is_picture
                && !line(object).items.iter().any(|item| {
                    let paint = item.element().map(Element::name);
                    paint.is_some_and(|name| name != "noFill" && FILLS.contains(&name))
                }) =>
        {
            line(object).put(paint(Some(&ShapeColor::theme(1))), LINE);
            change(object, edit, effects);
        }
        ShapeEdit::LineWidth(points) => set_width(line(object), *points),
        ShapeEdit::LineDash(name) => {
            line(object).put(Element::new("a:prstDash").with("val", *name), LINE);
        }
        ShapeEdit::LineCompound(compound) => {
            let word = match compound {
                Compound::Single => "sng",
                Compound::Double => "dbl",
                Compound::ThickThin => "thickThin",
                Compound::ThinThick => "thinThick",
                Compound::Triple => "tri",
            };
            line(object).tag.set("cmpd", word);
        }
        ShapeEdit::LineCap(cap) => {
            let word = match cap {
                Cap::Flat => "flat",
                Cap::Round => "rnd",
                Cap::Square => "sq",
            };
            line(object).tag.set("cap", word);
        }
        ShapeEdit::LineJoin(join) => {
            let join = match join {
                Join::Round => Element::new("a:round"),
                Join::Bevel => Element::new("a:bevel"),
                Join::Miter => Element::new("a:miter").with("lim", "800000"),
            };
            line(object).put(join, LINE);
        }
        ShapeEdit::LineHead { end, head } => {
            let tag = if *end { "a:tailEnd" } else { "a:headEnd" };
            line(object).put(head_xml(tag, *head), LINE);
        }
        ShapeEdit::Heads(start, end) => {
            for (tag, head) in [("a:headEnd", start), ("a:tailEnd", end)] {
                let head = Element::new(tag).with("type", head.unwrap_or("none"));
                line(object).put(head, LINE);
            }
        }
        ShapeEdit::Style(style) => restyle(object, style),
        ShapeEdit::Geometry(name) if is_shape || is_picture => {
            let geometry = Element::new("a:prstGeom")
                .with("prst", escape(name))
                .holding(Element::new("a:avLst"));
            look(object).put(geometry, LOOK);
        }
        ShapeEdit::Adjust(values) => {
            let Some(geometry) = look(object).child_mut("prstGeom") else {
                return;
            };
            let list = geometry.child_or("a:avLst", &[&["avLst"]]);
            // A shape that says one says all, or readers fill in others.
            for (name, value) in values {
                let formula = format!("val {}", value.round() as i64);
                let guides = list.items.iter_mut().filter_map(Item::element_mut);
                match guides
                    .into_iter()
                    .find(|g| g.tag.get("name").as_deref() == Some(name))
                {
                    Some(guide) => guide.tag.set("fmla", formula),
                    None => list.items.push(Item::Element(
                        Element::new("a:gd")
                            .with("name", escape(name))
                            .with("fmla", formula),
                    )),
                }
            }
        }
        ShapeEdit::Turn(degrees) => {
            let turn = (degrees.rem_euclid(360.) * 60_000.).round() as i64;
            let xfrm = transform(object);
            match turn {
                0 => xfrm.tag.remove("rot"),
                _ => xfrm.tag.set("rot", turn.to_string()),
            }
        }
        ShapeEdit::FlipAcross => flip(object, "flipH"),
        ShapeEdit::FlipDown => flip(object, "flipV"),
        ShapeEdit::Text(text) if is_shape => {
            if object.tag.has("textlink") {
                object.tag.set("textlink", "");
            }
            super::retype::retype(body(object), text);
        }
        ShapeEdit::Letters(edit) if is_shape => {
            super::retype::each_letters(body(object), &mut |props| letters(props, edit));
        }
        ShapeEdit::WordArt(style) if is_shape => {
            put_wordart(body(object), style.map_or(NO_WORDART, |s| s.xml));
        }
        ShapeEdit::Align(align) if is_shape => {
            let word = match align {
                TextAlign::Left => "l",
                TextAlign::Center => "ctr",
                TextAlign::Right => "r",
                TextAlign::Justify => "just",
                TextAlign::Distribute => "dist",
            };
            for item in &mut body(object).items {
                if let Some(paragraph) = item.element_mut().filter(|e| e.name() == "p") {
                    super::retype::paragraph_props(paragraph)
                        .tag
                        .set("algn", word);
                }
            }
        }
        ShapeEdit::Anchor(anchor) if is_shape => {
            body(object)
                .child_or("a:bodyPr", super::retype::BODY)
                .tag
                .set("anchor", anchor_word(*anchor));
        }
        // How much shows through the picture a shape is filled with.
        ShapeEdit::Transparency(by) if is_shape => {
            if let Some(blip) = look(object)
                .child_mut("blipFill")
                .and_then(|fill| fill.child_mut("blip"))
            {
                set_transparency(blip, *by);
            }
        }
        ShapeEdit::Body(edit) if is_shape => {
            let props = body(object).child_or("a:bodyPr", super::retype::BODY);
            change_body(props, *edit);
        }
        ShapeEdit::Effect(kind, part, value) => {
            change_effect(effect(effect_list(object, effects), *kind), *part, *value);
        }
        ShapeEdit::EffectColor(kind, color) => {
            color_effect(effect(effect_list(object, effects), *kind), color);
        }
        ShapeEdit::Look(look) => put_look(object, look, effects),
        ShapeEdit::NoEffect(kind) => {
            let names = names_of(*kind);
            // What the theme gives a shape only a list of its own takes
            // off. Excel writes the theme's others into it, and none for
            // a shadow the theme does not give either.
            if let Some(list) = theme_effects(object, effects)
                && (*kind != EffectKind::Shadow || names.iter().any(|n| list.child(n).is_some()))
            {
                look(object).put(list, LOOK);
            }
            if let Some(list) = look(object).child_mut("effectLst") {
                list.remove(names);
            }
        }
        _ if is_picture => change_picture(object, edit),
        _ => {}
    }
}

fn change_picture(object: &mut Element, edit: &ShapeEdit) {
    let share = |v: f64| ((v * 100_000.).round() as i64).to_string();
    match edit {
        ShapeEdit::Crop(sides) => {
            let fill = object.child_or("xdr:blipFill", PICTURE);
            fill.remove(&["srcRect"]);
            let mut crop = Element::new("a:srcRect");
            for (key, side) in ["l", "t", "r", "b"].iter().zip(sides) {
                let side = share(*side);
                if side != "0" {
                    crop.tag.set(key, side);
                }
            }
            if !crop.tag.attrs.is_empty() {
                fill.put(crop, IMAGE_FILL);
            }
        }
        ShapeEdit::Recolor(to) => {
            let blip = blip(object);
            blip.remove(BLIP[1]);
            // What washes a picture out is its light.
            if blip.child("lum").is_some_and(washes_out) {
                blip.remove(&["lum"]);
            }
            let color = |tag: &str, of: &str, changes: [(&str, &str); 2]| {
                let [first, second] = changes.map(|(name, by)| Element::new(name).with("val", by));
                Element::new(tag)
                    .with("val", of)
                    .holding(first)
                    .holding(second)
            };
            let preset = |name: &str| Element::new("a:prstClr").with("val", name);
            let theme = |index: u8| THEME.get(usize::from(index)).copied().unwrap_or("tx1");
            let new = match *to {
                Recolor::None => return,
                Recolor::Grayscale => Element::new("a:grayscl"),
                Recolor::BlackAndWhite(at) => Element::new("a:biLevel").with("thresh", share(at)),
                Recolor::Washout => Element::new("a:lum")
                    .with("bright", "70000")
                    .with("contrast", "-70000"),
                Recolor::Sepia => {
                    let changes = [("a:tint", "50000"), ("a:satMod", "180000")];
                    Element::new("a:duotone")
                        .holding(preset("black"))
                        .holding(color("a:srgbClr", "D9C3A5", changes))
                }
                Recolor::Dark(index) => {
                    let changes = [("a:tint", "45000"), ("a:satMod", "400000")];
                    Element::new("a:duotone")
                        .holding(preset("black"))
                        .holding(color("a:schemeClr", theme(index), changes))
                }
                Recolor::Light(index) => {
                    let changes = [("a:shade", "45000"), ("a:satMod", "135000")];
                    Element::new("a:duotone")
                        .holding(color("a:schemeClr", theme(index), changes))
                        .holding(preset("white"))
                }
            };
            blip.put(new, BLIP);
        }
        ShapeEdit::Light { bright, contrast } => {
            let blip = blip(object);
            blip.remove(&["lum"]);
            let mut light = Element::new("a:lum");
            for (key, by) in [("bright", bright), ("contrast", contrast)] {
                if share(*by) != "0" {
                    light.tag.set(key, share(*by));
                }
            }
            if !light.tag.attrs.is_empty() {
                blip.put(light, BLIP);
            }
        }
        ShapeEdit::Clear(color) => {
            let blip = blip(object);
            blip.remove(&["clrChange"]);
            if let Some(rgb) = color {
                let color = || Element::new("a:srgbClr").with("val", format!("{rgb:06X}"));
                let clear = color().holding(Element::new("a:alpha").with("val", "0"));
                let change = Element::new("a:clrChange")
                    .holding(Element::new("a:clrFrom").holding(color()))
                    .holding(Element::new("a:clrTo").holding(clear));
                blip.put(change, BLIP);
            }
        }
        ShapeEdit::Transparency(by) => set_transparency(blip(object), *by),
        ShapeEdit::Reset => {
            object.remove(&["style"]);
            let image = blip(object);
            image
                .items
                .retain(|item| item.element().is_some_and(|e| e.name() == "extLst"));
            let props = look(object);
            props
                .items
                .retain(|item| item.element().is_some_and(|e| e.name() == "xfrm"));
            let geometry = Element::new("a:prstGeom")
                .with("prst", "rect")
                .holding(Element::new("a:avLst"));
            props.put(geometry, LOOK);
        }
        _ => {}
    }
}

/// The effects the theme gives an object by its style, as a list of its
/// own, in the colour the style asks for them in: `None` where it has a
/// list already or the theme gives it nothing.
fn theme_effects(object: &Element, effects: &ThemeEffects) -> Option<Element> {
    if object.child("spPr").is_some_and(|look| {
        look.child("effectLst")
            .or(look.child("effectDag"))
            .is_some()
    }) {
        return None;
    }
    let asked = object.child("style")?.child("effectRef")?;
    let at: usize = asked.tag.get("idx")?.parse().ok()?;
    if at == 0 {
        return None;
    }
    let mut list = Element::parse(crate::theme::effect_list(effects, at)?)?;
    let color = asked.items.iter().find_map(Item::element);
    in_color(&mut list, color, &black());
    list.items.iter().find_map(Item::element)?;
    Some(list)
}

fn black() -> Element {
    Element::new("a:srgbClr").with("val", "000000")
}

/// Puts `color`, or `without` where there is none, where `within` says the
/// colour asked for (`phClr`), changed as is said there.
fn in_color(within: &mut Element, color: Option<&Element>, without: &Element) {
    for child in within.items.iter_mut().filter_map(Item::element_mut) {
        in_color(child, color, without);
        if child.name() == "schemeClr" && child.tag.get("val").as_deref() == Some("phClr") {
            let changes = std::mem::take(&mut child.items);
            *child = color.unwrap_or(without).clone();
            child.items.extend(changes);
        }
    }
}

/// The list of an object's own effects, which starts as the theme's.
fn effect_list<'a>(object: &'a mut Element, effects: &ThemeEffects) -> &'a mut Element {
    let of_theme = theme_effects(object, effects);
    let props = look(object);
    props.remove(&["effectDag"]);
    if let Some(list) = of_theme {
        props.put(list, LOOK);
    }
    props.child_or("a:effectLst", LOOK)
}

/// The list of the effects of a run's letters.
fn letters_effects(props: &mut Element) -> &mut Element {
    props.remove(&["effectDag"]);
    props.child_or("a:effectLst", LETTERS)
}

/// The effect of a kind a list has, put in as Excel first makes it when
/// there is none.
fn effect(list: &mut Element, kind: EffectKind) -> &mut Element {
    let (names, new): (&[&str], Element) = match kind {
        EffectKind::Shadow => (
            &["outerShdw", "innerShdw"],
            Element::new("a:outerShdw")
                .with("blurRad", "50800")
                .with("dist", "50800")
                .with("dir", "5400000")
                .with("algn", "ctr")
                .with("rotWithShape", "0")
                .holding(black().holding(Element::new("a:alpha").with("val", "43137"))),
        ),
        EffectKind::Reflection => (
            &["reflection"],
            Element::new("a:reflection")
                .with("stA", "45000")
                .with("endPos", "65000")
                .with("dist", "50800")
                .with("dir", "5400000")
                .with("sy", "-100000")
                .with("algn", "bl")
                .with("rotWithShape", "0"),
        ),
        EffectKind::Glow => (
            &["glow"],
            Element::new("a:glow").with("rad", "127000").holding(
                Element::new("a:schemeClr")
                    .with("val", "accent1")
                    .holding(Element::new("a:alpha").with("val", "40000")),
            ),
        ),
        EffectKind::SoftEdges => (&["softEdge"], Element::new("a:softEdge").with("rad", "0")),
    };
    let held = names
        .iter()
        .copied()
        .find(|name| list.child(name).is_some());
    let name = held.unwrap_or(names[0]);
    if held.is_none() {
        list.put(new, EFFECTS);
    }
    list.child_mut(name).expect("it was just put in")
}

/// The elements a kind of effect may be.
fn names_of(kind: EffectKind) -> &'static [&'static str] {
    match kind {
        EffectKind::Shadow => &["innerShdw", "outerShdw", "prstShdw"],
        EffectKind::Reflection => &["reflection"],
        EffectKind::Glow => &["glow"],
        EffectKind::SoftEdges => &["softEdge"],
    }
}

fn color_effect(effect: &mut Element, color: &ShapeColor) {
    if !matches!(effect.name(), "reflection" | "softEdge") {
        effect.items = vec![Item::Element(color_xml(color))];
    }
}

fn change_effect(effect: &mut Element, part: EffectPart, value: f64) {
    let share = ((value * 100_000.).round() as i64).to_string();
    let length = ((value * EMU_PER_POINT).round() as i64).to_string();
    let kind = effect.name().to_owned();
    let is_shadow = matches!(kind.as_str(), "outerShdw" | "innerShdw");
    match part {
        EffectPart::Transparency if kind == "reflection" => {
            let opaque = ((1. - value) * 100_000.).round() as i64;
            effect.tag.set("stA", opaque.to_string());
        }
        EffectPart::Transparency => {
            if let Some(color) = effect.items.iter_mut().find_map(Item::element_mut) {
                color.remove(&["alpha", "alphaMod", "alphaOff"]);
                if value > 0. {
                    let opaque = ((1. - value) * 100_000.).round() as i64;
                    let alpha = Element::new("a:alpha").with("val", opaque.to_string());
                    color.items.push(Item::Element(alpha));
                }
            }
        }
        EffectPart::Size => match kind.as_str() {
            "outerShdw" => {
                for key in ["sx", "sy"] {
                    match share == "100000" {
                        true => effect.tag.remove(key),
                        false => effect.tag.set(key, share.clone()),
                    }
                }
            }
            "reflection" => effect.tag.set("endPos", share),
            "glow" | "softEdge" => effect.tag.set("rad", length),
            _ => {}
        },
        EffectPart::Blur if is_shadow || kind == "reflection" => effect.tag.set("blurRad", length),
        EffectPart::Distance if is_shadow || kind == "reflection" => effect.tag.set("dist", length),
        EffectPart::Angle if is_shadow => {
            let angle = (value.rem_euclid(360.) * 60_000.).round() as i64;
            effect.tag.set("dir", angle.to_string());
        }
        _ => {}
    }
}

/// What a `bodyPr` holds.
const BODY_PROPS: &[&[&str]] = &[
    &["prstTxWarp"],
    &["noAutofit", "normAutofit", "spAutoFit"],
    &["scene3d"],
    &["sp3d", "flatTx"],
    &["extLst"],
];

fn change_body(props: &mut Element, edit: BodyEdit) {
    match edit {
        BodyEdit::Place(anchor, centered) => {
            props.tag.set("anchor", anchor_word(anchor));
            match centered {
                true => props.tag.set("anchorCtr", "1"),
                false => props.tag.remove("anchorCtr"),
            }
        }
        BodyEdit::Way(way) => match way {
            TextWay::Across => props.tag.remove("vert"),
            TextWay::Down => props.tag.set("vert", "vert"),
            TextWay::Up => props.tag.set("vert", "vert270"),
            TextWay::Stacked => props.tag.set("vert", "wordArtVert"),
        },
        BodyEdit::Grow(on) => {
            props.remove(BODY_PROPS[1]);
            if on {
                props.put(Element::new("a:spAutoFit"), BODY_PROPS);
            }
        }
        BodyEdit::Overflow(on) => {
            let word = if on { "overflow" } else { "clip" };
            props.tag.set("vertOverflow", word);
            props.tag.set("horzOverflow", word);
        }
        BodyEdit::Margin(side, emu) => {
            if let Some(key) = ["lIns", "tIns", "rIns", "bIns"].get(side) {
                props.tag.set(key, emu.to_string());
            }
        }
        BodyEdit::Wrap(on) => props.tag.set("wrap", if on { "square" } else { "none" }),
        BodyEdit::Warp(None) => props.remove(&["prstTxWarp"]),
        BodyEdit::Warp(Some(name)) => {
            let warp = Element::new("a:prstTxWarp").with("prst", name);
            props.put(warp.holding(Element::new("a:avLst")), BODY_PROPS);
        }
    }
}

/// Makes a share of an image show what is behind it.
fn set_transparency(blip: &mut Element, by: f64) {
    blip.remove(&["alphaModFix"]);
    if by > 0. {
        let amount = ((1. - by) * 100_000.).round() as i64;
        let fix = Element::new("a:alphaModFix").with("amt", amount.to_string());
        blip.put(fix, BLIP);
    }
}

/// The elements `xml` has side by side; none if it is not whole.
fn elements_of(xml: &str) -> Vec<Element> {
    let set = Element::parse(&format!("<set>{xml}</set>"));
    let items = set.map_or_else(Vec::new, |set| set.items);
    let element = |item: Item| match item {
        Item::Element(e) => Some(e),
        Item::Raw(_) => None,
    };
    items.into_iter().filter_map(element).collect()
}

fn put_effects(list: &mut Element, effects: Vec<Element>) {
    for effect in effects {
        list.put(effect, EFFECTS);
    }
}

/// What a style of WordArt sets of a run, and of the body of its text.
fn wordart_parts(xml: &str) -> (Option<Element>, Vec<Element>) {
    let mut elements = elements_of(xml).into_iter();
    (elements.next(), elements.collect())
}

/// Gives the letters of a text body a style of WordArt in the place of
/// what they have.
fn put_wordart(body: &mut Element, xml: &str) {
    let (letters, solid) = wordart_parts(xml);
    let Some(letters) = letters else {
        return;
    };
    super::retype::each_letters(body, &mut |props| {
        for (key, value) in &letters.tag.attrs {
            props.tag.set(key, value.clone());
        }
        props.remove(&["effectDag"]);
        for child in letters.items.iter().filter_map(Item::element) {
            props.put(child.clone(), LETTERS);
        }
    });
    let props = body.child_or("a:bodyPr", super::retype::BODY);
    props.remove(&["scene3d", "sp3d", "flatTx"]);
    for element in solid {
        props.put(element, BODY_PROPS);
    }
}

/// Gives an object what a look sets: a picture style in the place of all
/// that is said of its looks, an effect in the place of one of its kind.
fn put_look(object: &mut Element, new: &Look, effects: &ThemeEffects) {
    let elements = elements_of(new.xml);
    let is_effect = |e: &Element| EFFECTS.iter().any(|names| names.contains(&e.name()));
    if elements.iter().all(is_effect) {
        put_effects(effect_list(object, effects), elements);
        return;
    }
    let props = look(object);
    props.items.retain(|item| {
        item.element()
            .is_some_and(|e| matches!(e.name(), "xfrm" | "extLst"))
    });
    for element in elements {
        props.put(element, LOOK);
    }
}

/// Whether an `a:lum` is what Recolor > Washout writes.
pub(super) fn washes_out(light: &Element) -> bool {
    light.tag.get("bright").as_deref() == Some("70000")
        && light.tag.get("contrast").as_deref() == Some("-70000")
}

/// A picture's `blip`, which names its image.
pub(super) fn blip(object: &mut Element) -> &mut Element {
    object
        .child_or("xdr:blipFill", PICTURE)
        .child_or("a:blip", IMAGE_FILL)
}

const EMU_PER_POINT: f64 = 12_700.;

fn flip(object: &mut Element, key: &str) {
    let tag = &mut transform(object).tag;
    match matches!(tag.get(key).as_deref(), Some("1" | "true")) {
        true => tag.remove(key),
        false => tag.set(key, "1"),
    }
}

/// An object's `spPr`, or a group's `grpSpPr`.
fn look(object: &mut Element) -> &mut Element {
    if object.name() == "grpSp" {
        return object.child_or(
            "xdr:grpSpPr",
            &[&["nvGrpSpPr"], &["grpSpPr"], &OBJECTS, &["extLst"]],
        );
    }
    object.child_or("xdr:spPr", SHAPE)
}

fn transform(object: &mut Element) -> &mut Element {
    match object.name() {
        "graphicFrame" | "contentPart" => object.child_or(
            "xdr:xfrm",
            &[
                &["nvGraphicFramePr", "nvContentPartPr"],
                &["xfrm"],
                &["graphic"],
            ],
        ),
        _ => look(object).child_or("a:xfrm", LOOK),
    }
}

fn line(object: &mut Element) -> &mut Element {
    look(object).child_or("a:ln", LOOK)
}

fn body(shape: &mut Element) -> &mut Element {
    shape.child_or("xdr:txBody", SHAPE)
}

fn anchor_word(anchor: TextAnchor) -> &'static str {
    match anchor {
        TextAnchor::Top => "t",
        TextAnchor::Middle => "ctr",
        TextAnchor::Bottom => "b",
    }
}

/// Sets the width of a line in points.
fn set_width(line: &mut Element, points: f64) {
    let width = (points * EMU_PER_POINT).round() as i64;
    line.tag.set("w", width.to_string());
}

/// An end of a line, saying its size where that is not the middle one, as
/// Excel does.
fn head_xml(tag: &str, head: Option<Head>) -> Element {
    let Some(head) = head else {
        return Element::new(tag).with("type", "none");
    };
    let mut out = Element::new(tag).with(
        "type",
        match head.kind {
            HeadKind::Triangle => "triangle",
            HeadKind::Stealth => "stealth",
            HeadKind::Diamond => "diamond",
            HeadKind::Oval => "oval",
            HeadKind::Open => "arrow",
        },
    );
    for (key, size) in [("w", head.width), ("len", head.length)] {
        if size != 1 {
            out.tag.set(key, if size == 0 { "sm" } else { "lg" });
        }
    }
    out
}

/// The element that paints as `fill`; none for a picture, which needs its
/// part, and for the fill of a group.
fn fill_xml(fill: &Fill) -> Option<Element> {
    Some(match fill {
        Fill::None => paint(None),
        Fill::Solid(color) => paint(Some(color)),
        Fill::Gradient(gradient) => gradient_xml(gradient),
        Fill::Pattern { name, ink, ground } => Element::new("a:pattFill")
            .with("prst", escape(name))
            .holding(Element::new("a:fgClr").holding(color_xml(ink)))
            .holding(Element::new("a:bgClr").holding(color_xml(ground))),
        Fill::Picture(_) | Fill::Group => return None,
    })
}

fn gradient_xml(gradient: &Gradient) -> Element {
    let share = |v: f64| ((v * 100_000.).round() as i64).to_string();
    let mut stops = Element::new("a:gsLst");
    for (at, color) in &gradient.stops {
        let stop = Element::new("a:gs").with("pos", share(*at));
        stops = stops.holding(stop.holding(color_xml(color)));
    }
    let out = Element::new("a:gradFill")
        .with("flip", "none")
        .with("rotWithShape", if gradient.turns { "1" } else { "0" })
        .holding(stops);
    let sides = |mut to: Element, sides: [f64; 4]| {
        for (key, side) in ["l", "t", "r", "b"].iter().zip(sides) {
            if share(side) != "0" {
                to.tag.set(key, share(side));
            }
        }
        to
    };
    let (word, focus) = match gradient.way {
        GradientWay::Linear { angle, scaled } => {
            let angle = (angle.rem_euclid(360.) * 60_000.).round() as i64;
            return out
                .holding(
                    Element::new("a:lin")
                        .with("ang", angle.to_string())
                        .with("scaled", if scaled { "1" } else { "0" }),
                )
                .holding(Element::new("a:tileRect"));
        }
        GradientWay::Circle(focus) => ("circle", focus),
        GradientWay::Rect(focus) => ("rect", focus),
        GradientWay::Outline(focus) => ("shape", focus),
    };
    let [l, t, r, b] = focus;
    // One from a corner is a quarter of a whole one, which reaches as far
    // again past the other sides.
    let beyond = |near: f64, far: f64| match (near == far, near) {
        (true, 1.) => (0., -1.),
        (true, 0.) => (-1., 0.),
        _ => (0., 0.),
    };
    let ((left, right), (top, bottom)) = (beyond(l, r), beyond(t, b));
    out.holding(
        Element::new("a:path")
            .with("path", word)
            .holding(sides(Element::new("a:fillToRect"), [l, t, 1. - r, 1. - b])),
    )
    .holding(sides(
        Element::new("a:tileRect"),
        [left, top, right, bottom],
    ))
}

fn letters(props: &mut Element, edit: &LetterEdit) {
    let flag = |on: bool| if on { "1" } else { "0" };
    match edit {
        LetterEdit::Bold(on) => props.tag.set("b", flag(*on)),
        LetterEdit::Italic(on) => props.tag.set("i", flag(*on)),
        LetterEdit::Underline(on) => props.tag.set("u", if *on { "sng" } else { "none" }),
        LetterEdit::Size(points) => props
            .tag
            .set("sz", ((points * 100.).round() as i64).to_string()),
        LetterEdit::Color(Some(color)) => props.put(paint(Some(color)), LETTERS),
        LetterEdit::Color(None) => props.remove(FILLS),
        LetterEdit::Fill(fill) => {
            if let Some(fill) = fill_xml(fill) {
                props.put(fill, LETTERS);
            }
        }
        LetterEdit::Line(fill) => {
            if let Some(fill) = fill_xml(fill) {
                props.child_or("a:ln", LETTERS).put(fill, LINE);
            }
        }
        LetterEdit::LineWidth(points) => set_width(props.child_or("a:ln", LETTERS), *points),
        LetterEdit::LineDash(name) => {
            let dash = Element::new("a:prstDash").with("val", *name);
            props.child_or("a:ln", LETTERS).put(dash, LINE);
        }
        LetterEdit::Family(name) => {
            for tag in ["a:latin", "a:cs"] {
                props.put(Element::new(tag).with("typeface", escape(name)), LETTERS);
            }
        }
        LetterEdit::Look(look) => put_effects(letters_effects(props), elements_of(look.xml)),
        LetterEdit::Effect(kind, part, value) => {
            change_effect(effect(letters_effects(props), *kind), *part, *value);
        }
        LetterEdit::EffectColor(kind, color) => {
            color_effect(effect(letters_effects(props), *kind), color);
        }
        LetterEdit::NoEffect(kind) => {
            if let Some(list) = props.child_mut("effectLst") {
                list.remove(names_of(*kind));
            }
        }
    }
}

/// Gives an object one of the theme's looks, taking off what it says of
/// its own.
fn restyle(object: &mut Element, style: &ThemeStyle) {
    let is_line = object.name() == "cxnSp";
    if object.name() == "pic" {
        return;
    }
    let props = look(object);
    props.remove(FILLS);
    props.remove(&["effectLst", "effectDag"]);
    if let Some(line) = props.child_mut("ln") {
        // An arrow stays one.
        line.items.retain(
            |item| matches!(item, Item::Element(e) if matches!(e.name(), "headEnd" | "tailEnd")),
        );
        for key in ["w", "cmpd", "cap", "algn"] {
            line.tag.remove(key);
        }
    }
    let part = |tag: &str, idx: String, color: &ShapeColor| {
        Element::new(tag).with("idx", idx).holding(color_xml(color))
    };
    let (line, fill) = (&style.line, &style.fill);
    let fill = if is_line { &(0, fill.1.clone()) } else { fill };
    let text = if is_line {
        &ShapeColor::theme(1)
    } else {
        &style.text
    };
    let element = Element::new("xdr:style")
        .holding(part("a:lnRef", line.0.to_string(), &line.1))
        .holding(part("a:fillRef", fill.0.to_string(), &fill.1))
        .holding(part("a:effectRef", style.effect.to_string(), &fill.1))
        .holding(part("a:fontRef", "minor".to_owned(), text));
    object.put(element, SHAPE);
    if !is_line && object.child_mut("txBody").is_some() {
        super::retype::each_letters(body(object), &mut |props| props.remove(FILLS));
    }
}

fn paint(color: Option<&ShapeColor>) -> Element {
    match color {
        Some(color) => Element::new("a:solidFill").holding(color_xml(color)),
        None => Element::new("a:noFill"),
    }
}

/// A solid fill of `color`, as a file has it.
pub(crate) fn paint_xml(color: &ShapeColor) -> String {
    paint(Some(color)).to_xml()
}

/// A gradient as a file has it.
pub(crate) fn gradient_text(gradient: &Gradient) -> String {
    gradient_xml(gradient).to_xml()
}

/// The theme's colours by the names a shape gives them.
const THEME: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

fn color_xml(color: &ShapeColor) -> Element {
    let mut out = match color.base {
        ColorBase::Rgb(rgb) => Element::new("a:srgbClr").with("val", format!("{rgb:06X}")),
        ColorBase::Theme(index) => Element::new("a:schemeClr").with(
            "val",
            THEME.get(usize::from(index)).copied().unwrap_or("tx1"),
        ),
        ColorBase::Asked => Element::new("a:schemeClr").with("val", "phClr"),
    };
    for change in &color.changes {
        let share = |tag: &str, v: f64| {
            Element::new(&format!("a:{tag}"))
                .with("val", ((v * 100_000.).round() as i64).to_string())
        };
        let angle = |tag: &str, v: f64| {
            Element::new(&format!("a:{tag}"))
                .with("val", ((v * 60_000.).round() as i64).to_string())
        };
        out = out.holding(match *change {
            ColorChange::Tint(v) => share("tint", v),
            ColorChange::Shade(v) => share("shade", v),
            ColorChange::LumMod(v) => share("lumMod", v),
            ColorChange::LumOff(v) => share("lumOff", v),
            ColorChange::Lum(v) => share("lum", v),
            ColorChange::SatMod(v) => share("satMod", v),
            ColorChange::SatOff(v) => share("satOff", v),
            ColorChange::Sat(v) => share("sat", v),
            ColorChange::HueMod(v) => share("hueMod", v),
            ColorChange::HueOff(v) => angle("hueOff", v),
            ColorChange::Hue(v) => angle("hue", v),
            ColorChange::Alpha(v) => share("alpha", v),
            ColorChange::AlphaMod(v) => share("alphaMod", v),
            ColorChange::AlphaOff(v) => share("alphaOff", v),
            ColorChange::Gray => Element::new("a:gray"),
            ColorChange::Inverse => Element::new("a:inv"),
            ColorChange::Complement => Element::new("a:comp"),
        });
    }
    out
}

/// A group of `members`, back to front, each with the box it fills on the
/// sheet in EMU (left, top, width, height; around it turned to the nearest
/// quarter), and the group's own in `at`. Members that are in the file as
/// they are stay so, `number` being one no object of the sheet has; others
/// carry what they name. A member that is not a shape or a picture cannot
/// be grouped: `None`.
pub fn grouped(
    members: &[(Drawing, [i64; 4])],
    name: &str,
    number: u32,
    anchor: Anchor,
    at: [i64; 4],
) -> Option<Drawing> {
    let in_file = members
        .iter()
        .all(|(d, _)| d.source.is_some() && d.carried.is_none());
    let mut group = Drawing {
        id: zcel_core::DrawingId(0),
        name: name.to_owned(),
        description: None,
        hidden: false,
        decorative: false,
        rules: Rules::default(),
        anchor,
        kind: DrawingKind::Other("grpSp".into()),
        source: None,
        carried: None,
        moved_from: None,
    };
    let (open, corners, close, _) = anchor_parts(&group);
    let open = open.replace(r#" editAs="twoCell""#, "");
    let mut root = Element::parse(&format!("{open}{close}"))?;
    let [x, y, w, h] = at;
    let mut element = Element::parse(&format!(
        r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="{number}" {}/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/><a:chOff x="{x}" y="{y}"/><a:chExt cx="{w}" cy="{h}"/></a:xfrm></xdr:grpSpPr></xdr:grpSp>"#,
        names(&group)
    ))?;
    let mut all = Carried::default();
    let mut images: HashMap<String, Arc<Picture>> = HashMap::new();
    let mut next = number + 1;
    let prefix = |member: usize| match in_file {
        true => String::new(),
        false => format!("m{member}"),
    };
    for (number, (member, [x, y, w, h])) in members.iter().enumerate() {
        let (xml, carried) = match (&member.kind, &member.source) {
            (DrawingKind::Shape(object), Some((xml, _))) => {
                object.visit(&mut |o| {
                    if let ObjectKind::Shape(s) = &o.kind
                        && let Some(Fill::Picture(fill)) = &s.fill
                    {
                        images.insert(
                            format!("{}{}", prefix(number), fill.rel),
                            fill.picture.clone(),
                        );
                    }
                });
                (with_links(xml, object), member.carried.clone())
            }
            (DrawingKind::Picture(object), source) => {
                let picture = member.kind.image()?;
                let (xml, id) = match (source, object.picture()) {
                    (Some((xml, _)), Some(fill)) if in_file || member.carried.is_some() => {
                        (xml.to_string(), &*fill.rel)
                    }
                    (Some((xml, _)), _) => (rebound(xml, "rId1")?, "rId1"),
                    _ => (picture_xml(member, "rId1", 2), "rId1"),
                };
                let carried = member.carried.clone();
                let carried = carried.unwrap_or_else(|| Arc::new(carrying(picture)));
                images.insert(format!("{}{id}", prefix(number)), picture.clone());
                (xml, Some(carried))
            }
            _ => return None,
        };
        let xml = with_props(&xml, member);
        let carried = match carried {
            Some(carried) => carried,
            None if in_file => Arc::default(),
            None => return None,
        };
        // What the member names keeps apart from what the others do.
        let ids: HashMap<&str, String> = carried
            .rels
            .iter()
            .map(|r| (&*r.id, format!("{}{}", prefix(number), r.id)))
            .collect();
        let xml = match in_file {
            true => xml,
            false => copies::with_ids(&copies::renumbered(&xml, &mut next), &ids),
        };
        let base = all.parts.len();
        let shift = |rel: &CarriedRel, id: String| CarriedRel {
            id,
            kind: rel.kind.clone(),
            target: match &rel.target {
                CarriedTarget::Part(at) => CarriedTarget::Part(at + base),
                other => other.clone(),
            },
        };
        for rel in &carried.rels {
            all.rels.push(shift(rel, ids[&*rel.id].clone()));
        }
        for part in &carried.parts {
            let rels = part.rels.iter().map(|r| shift(r, r.id.clone())).collect();
            all.parts.push(CarriedPart {
                rels,
                ..part.clone()
            });
        }
        let mut anchor = Element::parse(&xml)?;
        for (key, value) in &anchor.tag.attrs {
            if key.starts_with("xmlns:") && !root.tag.has(key) {
                root.tag.attrs.push((key.clone(), value.clone()));
            }
        }
        for object in objects(&mut anchor) {
            let sideways = place_of(object).is_sideways();
            set_box(object, [*x, *y, *w, *h], sideways);
        }
        element
            .items
            .extend(anchor.items.into_iter().filter(|item| {
                matches!(item, Item::Element(e)
                if e.name() == "AlternateContent" || OBJECTS.contains(&e.name()))
            }));
    }
    root.items.push(Item::Raw(corners));
    root.items.push(Item::Element(element));
    root.items
        .push(Item::Element(Element::new("xdr:clientData")));
    let xml = root.to_xml();
    let object = super::super::shapes::read(&xml, &mut |id| images.get(id).cloned())?;
    group.kind = DrawingKind::Shape(Arc::new(object));
    group.source = Some((xml.into(), anchor));
    group.carried = (!in_file).then(|| Arc::new(all));
    Some(group)
}

/// A number no object of a sheet's drawings has in the file.
pub fn free_number(book: &Book, sheet: zcel_core::SheetId) -> u32 {
    let used = book
        .drawings(sheet)
        .filter_map(|d| d.source.as_ref())
        .flat_map(|(xml, _)| shape_ids(xml));
    // The first is the sheet's own.
    zcel_core::free_number(used.chain([1]))
}

/// Where an object's transform puts it.
fn place_of(object: &mut Element) -> Place {
    let xfrm = transform(object);
    let number = |of: &mut Element, name: &str, key: &str| {
        of.child_mut(name)
            .and_then(|e| e.tag.get(key)?.trim().parse::<f64>().ok())
            .unwrap_or(0.)
    };
    let flag = |of: &Element, key: &str| matches!(of.tag.get(key).as_deref(), Some("1" | "true"));
    Place {
        x: number(xfrm, "off", "x"),
        y: number(xfrm, "off", "y"),
        w: number(xfrm, "ext", "cx"),
        h: number(xfrm, "ext", "cy"),
        turn: xfrm
            .tag
            .get("rot")
            .and_then(|r| r.parse::<f64>().ok())
            .unwrap_or(0.)
            / 60_000.,
        flip_h: flag(xfrm, "flipH"),
        flip_v: flag(xfrm, "flipV"),
    }
}

/// Puts an object where the box around it is `at`; one on its side has its
/// width down the box.
fn set_box(object: &mut Element, [x, y, w, h]: [i64; 4], sideways: bool) {
    let at = if sideways {
        [x + (w - h) / 2, y + (h - w) / 2, h, w]
    } else {
        [x, y, w, h]
    };
    let xfrm = transform(object);
    const PARTS: &[&[&str]] = &[&["off"], &["ext"], &["chOff"], &["chExt"]];
    for (tag, keys, values) in [
        ("a:off", ["x", "y"], [at[0], at[1]]),
        ("a:ext", ["cx", "cy"], [at[2], at[3]]),
    ] {
        let part = xfrm.child_or(tag, PARTS);
        for (key, value) in keys.iter().zip(values) {
            part.tag.set(key, value.to_string());
        }
    }
}

/// `xml`, the element of a picture, naming its image as `rid` and nothing
/// else of the drawing part it was in.
pub(super) fn rebound(xml: &str, rid: &str) -> Option<String> {
    fn alone(of: &mut Element) {
        for item in &mut of.items {
            if let Some(child) = item.element_mut() {
                alone(child);
            }
        }
        of.items.retain(|item| {
            item.element().is_none_or(|e| {
                e.name() == "blip" || !e.tag.attrs.iter().any(|(k, _)| k.starts_with("r:"))
            })
        });
        // An extension with nothing left in it.
        if of.name() == "extLst" {
            of.items.retain(|item| {
                item.element().is_none_or(|ext| {
                    ext.items.iter().any(|i| {
                        i.element()
                            .is_none_or(|e| e.name() != "imgProps" || !e.items.is_empty())
                    })
                })
            });
        }
    }
    let mut root = Element::parse(xml)?;
    alone(&mut root);
    let mut ways = objects(&mut root);
    if ways.is_empty() || ways.iter().any(|o| o.name() != "pic") {
        return None;
    }
    for object in &mut ways {
        let blip = blip(object);
        blip.tag
            .attrs
            .retain(|(key, _)| !matches!(local(key), "embed" | "link"));
        blip.tag.set("xmlns:r", R_NS);
        blip.tag.set("r:embed", rid);
    }
    for (key, url) in [("xmlns:xdr", XDR_NS), ("xmlns:a", A_NS)] {
        if !root.tag.has(key) {
            root.tag.set(key, url);
        }
    }
    Some(root.to_xml())
}

/// The members of the group `drawing`, back to front, each where it shows
/// when the group fills the box `at` (in EMU, around the group turned to
/// the nearest quarter), turned and flipped as the group turned and
/// flipped it. `anchor` gives the anchor of a box.
pub fn ungrouped(
    drawing: &Drawing,
    at: [i64; 4],
    anchor: &dyn Fn([i64; 4]) -> Anchor,
) -> Option<Vec<Drawing>> {
    let (DrawingKind::Shape(object), Some((xml, _))) = (&drawing.kind, &drawing.source) else {
        return None;
    };
    let ObjectKind::Group { space, members, .. } = &object.kind else {
        return None;
    };
    let mut root = Element::parse(&with_links(xml, object))?;
    let mut tag = root.tag.clone();
    if local(&tag.name) == "AlternateContent" {
        return None;
    }
    tag.remove("editAs");
    let group = objects(&mut root).into_iter().next()?;
    let own = place_of(group);
    let fill = look(group)
        .items
        .iter()
        .filter_map(Item::element)
        .find(|e| FILLS.contains(&e.name()) && e.name() != "grpFill")
        .cloned();
    let parts: Vec<Element> = std::mem::take(&mut group.items)
        .into_iter()
        .filter_map(|item| match item {
            Item::Element(e) if e.name() == "AlternateContent" || OBJECTS.contains(&e.name()) => {
                Some(e)
            }
            _ => None,
        })
        .collect();
    if parts.len() != members.len() {
        return None;
    }
    let [bx, by, bw, bh] = at.map(|v| v as f64);
    let center = (bx + bw / 2., by + bh / 2.);
    let (w, h) = if own.is_sideways() {
        (bh, bw)
    } else {
        (bw, bh)
    };
    let scale = |of: f64, own: f64| if own > 0. { of / own } else { 1. };
    let (sx, sy) = (scale(w, space[2]), scale(h, space[3]));
    let (sin, cos) = own.turn.to_radians().sin_cos();
    let mut out = Vec::new();
    for (mut part, member) in parts.into_iter().zip(members) {
        let p = &member.place;
        let (mx, my) = if p.is_sideways() { (sy, sx) } else { (sx, sy) };
        let (pw, ph) = (p.w * mx, p.h * my);
        // From the group's middle, flipped and then turned with it.
        let mut dx = (p.x + p.w / 2. - space[0]) * sx - w / 2.;
        let mut dy = (p.y + p.h / 2. - space[1]) * sy - h / 2.;
        if own.flip_h {
            dx = -dx;
        }
        if own.flip_v {
            dy = -dy;
        }
        let (cx, cy) = (
            center.0 + dx * cos - dy * sin,
            center.1 + dx * sin + dy * cos,
        );
        // Mirrored, it turns the other way.
        let mirrored = own.flip_h != own.flip_v;
        let turn = own.turn + if mirrored { -p.turn } else { p.turn };
        let sideways = Place { turn, ..*p }.is_sideways();
        let (w, h) = if sideways { (ph, pw) } else { (pw, ph) };
        let place = [cx - w / 2., cy - h / 2., w, h].map(|v| v.round() as i64);
        let ways = match part.name() {
            "AlternateContent" => objects(&mut part),
            _ => vec![&mut part],
        };
        for object in ways {
            change(object, &ShapeEdit::Turn(turn), &ThemeEffects::default());
            if own.flip_h {
                flip(object, "flipH");
            }
            if own.flip_v {
                flip(object, "flipV");
            }
            set_box(object, place, sideways);
            if let Some(fill) = &fill
                && object.name() == "sp"
                && look(object).child_mut("grpFill").is_some()
            {
                look(object).put(fill.clone(), LOOK);
            }
        }
        let anchor = anchor(place);
        let prefix = tag.name.rsplit_once(':').map_or("", |(p, _)| p);
        let prefix = match prefix {
            "" => String::new(),
            p => format!("{p}:"),
        };
        let (from, to) = match anchor {
            Anchor::TwoCell { from, to, .. } => (from, to),
            _ => return None,
        };
        let element = Element {
            tag: Tag {
                name: format!("{prefix}twoCellAnchor"),
                attrs: tag.attrs.clone(),
            },
            items: vec![
                Item::Raw(format!(
                    "<{prefix}from>{}</{prefix}from><{prefix}to>{}</{prefix}to>",
                    marker_xml(&prefix, from),
                    marker_xml(&prefix, to)
                )),
                Item::Element(part),
                Item::Raw(format!("<{prefix}clientData/>")),
            ],
        };
        let xml = element.to_xml();
        let child = Child {
            name: element.tag.name.clone(),
            xml: xml.clone(),
        };
        let (name, description, read, kind) =
            read_anchor(&child, &mut |id| image_of(object, id), &mut |_| None);
        let named = relationship_ids(&xml);
        let carried = drawing.carried.as_ref().map(|carried| {
            let rels = carried.rels.iter().filter(|r| named.contains(&r.id));
            Arc::new(Carried {
                rels: rels.cloned().collect(),
                parts: carried.parts.clone(),
            })
        });
        out.push(Drawing {
            id: zcel_core::DrawingId(0),
            name,
            description,
            hidden: member.hidden,
            decorative: zcel_core::marked_decorative(&xml),
            rules: Rules {
                prints: drawing.rules.prints,
                locked: drawing.rules.locked,
                ..Rules::of(&xml)
            },
            anchor: read,
            kind,
            source: Some((xml.into(), read)),
            carried,
            moved_from: None,
        });
    }
    Some(out)
}
