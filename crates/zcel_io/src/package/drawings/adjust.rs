//! A picture's Corrections, tone, saturation and artistic effects. Excel
//! 365 keeps the image as it was beside the one it shows, with the list of
//! what made the second of the first; so does zcel, which makes the image
//! shown from the one that was whenever the list changes.

use zcel_core::PictureFormat;
use zcel_core::shape::adjust::{PictureEffect, changed};

use super::tree::{Element, Item};
use super::*;
use crate::raster::{self, Original};

/// What an element of zcel's names the image as it was by.
pub(super) const LAYER_ID: &str = "zcelLayer";
const A14_NS: &str = "http://schemas.microsoft.com/office/drawing/2010/main";

/// A picture about to have its image made anew. Making it takes as long as
/// the image is large, so it can be done on another thread.
#[derive(Debug, Clone)]
pub struct Adjusting {
    /// The picture as it can stand anywhere, and its element.
    of: Drawing,
    root: Element,
    was: Anchor,
    carried: Arc<Carried>,
    now: Arc<Picture>,
    original: Original,
    layer: Option<CarriedPart>,
    effects: Vec<PictureEffect>,
    /// Their elements.
    list: Vec<Element>,
}

/// `drawing`, a picture on `sheet` of `book`, with `changes` made to its
/// effects, each in the place of the one of its kind. `package` is the file
/// the book was read from. `None` when that changes nothing, or for a
/// picture that is not of dots: what is drawn of lines has no such effects
/// in Excel either.
pub fn adjusting(
    book: &Book,
    sheet: zcel_core::SheetId,
    drawing: &Drawing,
    package: Option<&[u8]>,
    changes: &[PictureEffect],
) -> Option<Adjusting> {
    let fill = drawing.kind.object()?.picture()?;
    let effects = changed(&fill.effects, changes);
    let mut new = begin(book, sheet, drawing, package)?;
    // Excel's brightness and contrast are one thing to its menus, whichever
    // way a file says them. A picture washed out by Recolor stays so.
    let lit = changes
        .iter()
        .any(|c| matches!(c, PictureEffect::Light { .. }));
    let mut same = effects == fill.effects;
    if lit {
        for object in edits::objects(&mut new.root) {
            let blip = edits::blip(object);
            if blip.child("lum").is_some_and(|l| !edits::washes_out(l)) {
                blip.remove(&["lum"]);
                same = false;
            }
        }
    }
    if same {
        return None;
    }
    let mut old = std::mem::take(&mut new.list);
    new.list = effects
        .iter()
        .map(|effect| {
            let kept = old.iter().position(|e| read(e).as_ref() == Some(effect));
            kept.map_or_else(|| element(effect), |at| old.remove(at))
        })
        .collect();
    new.effects = effects;
    Some(new)
}

/// `drawing` with the image it had before any effect, for Reset Picture;
/// `None` when it has none.
pub fn restoring(
    book: &Book,
    sheet: zcel_core::SheetId,
    drawing: &Drawing,
    package: Option<&[u8]>,
) -> Option<Adjusting> {
    let mut new = begin(book, sheet, drawing, package)?;
    new.layer.as_ref()?;
    new.effects.clear();
    new.list.clear();
    Some(new)
}

/// The image `drawing` had before any effect, when it is kept beside the
/// one shown.
pub fn image_before(
    book: &Book,
    sheet: zcel_core::SheetId,
    drawing: &Drawing,
    package: Option<&[u8]>,
) -> Option<ImageBefore> {
    let of = begin(book, sheet, drawing, package)?;
    of.layer.is_some().then_some(ImageBefore(of.original))
}

/// An image kept beside the one shown.
#[derive(Debug, Clone)]
pub struct ImageBefore(Original);

impl ImageBefore {
    /// It as a file every part of zcel reads. That takes as long as the
    /// image is large.
    pub fn read(&self) -> Option<Picture> {
        self.0.picture()
    }
}

fn begin(
    book: &Book,
    sheet: zcel_core::SheetId,
    drawing: &Drawing,
    package: Option<&[u8]>,
) -> Option<Adjusting> {
    let now = Arc::clone(drawing.kind.image()?);
    if now.format.is_metafile() || now.format == PictureFormat::Svg {
        return None;
    }
    let of = edits::with_element(&copies::copied(book, sheet, drawing, package)?)?;
    let (xml, was) = of.source.clone()?;
    let carried = Arc::clone(of.carried.as_ref()?);
    let mut root = Element::parse(&xml)?;
    let object = edits::objects(&mut root).into_iter().next()?;
    let blip = edits::blip(object);
    let mut layer = None;
    let mut list = Vec::new();
    for ext in children_of(blip.child("extLst")) {
        // A drawing the image stands in for, where that can be drawn.
        if ext.child("svgBlip").is_some() {
            return None;
        }
        let Some(kept) = ext.child("imgProps").and_then(|p| p.child("imgLayer")) else {
            continue;
        };
        let id = kept.tag.attrs.iter().find(|(k, _)| local(k) == "embed");
        let rel = carried
            .rels
            .iter()
            .find(|r| Some(&r.id) == id.map(|i| &i.1));
        layer = rel.and_then(|r| match r.target {
            CarriedTarget::Part(at) => carried.parts.get(at).cloned(),
            CarriedTarget::External(_) => None,
        });
        // Without the image it was, there is nothing to make it anew from.
        layer.as_ref()?;
        list = children_of(Some(kept)).cloned().collect();
    }
    let bytes = layer.as_ref().map_or(&now.bytes, |l| &l.bytes);
    Some(Adjusting {
        original: Original(Arc::clone(bytes)),
        root,
        was,
        carried,
        now,
        layer,
        effects: Vec::new(),
        list,
        of,
    })
}

fn children_of(element: Option<&Element>) -> impl Iterator<Item = &Element> {
    let items = element.into_iter().flat_map(|e| &e.items);
    items.filter_map(Item::element)
}

/// The effect an `a14:imgEffect` holds.
fn read(element: &Element) -> Option<PictureEffect> {
    let node = crate::charts::Node::parse(&element.to_xml())?;
    let effect = node.child("imgEffect")?.children.first()?;
    Some(super::super::shapes::effect(effect))
}

/// `effect` as Excel writes it: what is as it would be anyway left out.
fn element(effect: &PictureEffect) -> Element {
    let numbers = |name: &str, all: &[(&str, f64)]| {
        let mut element = Element::new(name);
        for (key, value) in all {
            let value = (value * 100_000.).round() as i64;
            if value != 0 {
                element.tag.set(key, value.to_string());
            }
        }
        element
    };
    let inner = match effect {
        PictureEffect::NoBackground => Element::new("a14:backgroundRemoval"),
        PictureEffect::Artistic { name, values } => {
            let mut element = Element::new(&format!("a14:{name}"));
            for (key, value) in values {
                element.tag.set(key, value.to_string());
            }
            element
        }
        PictureEffect::Sharpen(by) => numbers("a14:sharpenSoften", &[("amount", *by)]),
        PictureEffect::Temperature(kelvins) => Element::new("a14:colorTemperature")
            .with("colorTemp", (kelvins.round() as i64).to_string()),
        PictureEffect::Saturation(by) => {
            Element::new("a14:saturation").with("sat", ((by * 100_000.).round() as i64).to_string())
        }
        PictureEffect::Light { bright, contrast } => numbers(
            "a14:brightnessContrast",
            &[("bright", *bright), ("contrast", *contrast)],
        ),
    };
    Element::new("a14:imgEffect").holding(inner)
}

impl Adjusting {
    /// How many dots the image has, or the one it is made from if that has
    /// more: what making it anew takes goes by it. A file can keep a large
    /// image beside a small one shown.
    pub fn dots(&self) -> u64 {
        let size = self.now.pixel_size();
        let shown = size.map_or(u64::MAX, |(w, h)| u64::from(w) * u64::from(h));
        shown.max(self.original.dots().unwrap_or(0))
    }

    /// The picture with its image made anew; `None` when the image it was
    /// cannot be read or is too large to be.
    pub fn make(self) -> Option<Drawing> {
        let show = |picture, made| {
            edits::showing(
                self.root.clone(),
                &self.of,
                self.was,
                &self.carried,
                Arc::new(picture),
                made,
            )
        };
        if self.effects.is_empty() {
            return show(self.original.picture()?, None);
        }
        let picture = raster::adjusted(&self.original, &self.effects, &self.now)?;
        let layer = match &self.layer {
            Some(layer) => layer.clone(),
            None => layer_of(&self.now)?,
        };
        let mut kept = Element::new("a14:imgLayer").with("r:embed", LAYER_ID);
        kept.items
            .extend(self.list.iter().cloned().map(Item::Element));
        let props = Element::new("a14:imgProps")
            .with("xmlns:a14", A14_NS)
            .holding(kept);
        show(picture, Some((props, &layer)))
    }
}

/// The part that keeps `picture` as the image it was. Excel writes JPEG XR
/// there, and reads PNG and JPEG as well.
fn layer_of(picture: &Picture) -> Option<CarriedPart> {
    let as_png;
    let kept = match picture.format {
        PictureFormat::Png | PictureFormat::Jpeg => picture,
        _ => {
            as_png = raster::adjusted(&Original(Arc::clone(&picture.bytes)), &[], picture)?;
            &as_png
        }
    };
    Some(CarriedPart {
        name: format!("xl/media/hdphoto1.{}", kept.format.extension()),
        content_type: Some(kept.format.mime().to_owned()),
        bytes: Arc::clone(&kept.bytes),
        rels: Vec::new(),
    })
}
