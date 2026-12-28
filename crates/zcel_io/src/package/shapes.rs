//! Shapes as a drawing part has them (`xdr:sp`, `xdr:cxnSp`, `xdr:grpSp`
//! and the pictures inside groups), read into the shapes of
//! `zcel_core::shape`, and the parts of a theme their styles name. What a
//! save writes back is the element as it was read (`drawings.rs`), so what
//! is not modelled here is only not drawn.

use std::sync::Arc;

use zcel_core::shape::adjust::PictureEffect;
use zcel_core::shape::color::{ColorBase, ColorChange, ShapeColor};
use zcel_core::shape::effect::{Effects, Reflection, Shadow, Tone};
use zcel_core::shape::geometry::{Command, Definition, Geometry, Guide, PathDef, PathFill, Site};
use zcel_core::shape::line::{Compound, Head, HeadKind};
use zcel_core::shape::mark::{Cap, Join};
use zcel_core::shape::text::{
    Bullet, Paragraph, RunLook, Spacing, TextAlign, TextAnchor, TextBody, TextFit, TextRun,
    TextWay, Underline,
};
use zcel_core::shape::warp::Warp;
use zcel_core::shape::{
    Dash, Fill, Gradient, GradientWay, LineLook, Object, ObjectKind, PictureFill, PictureLay,
    Place, Shape, ShapeStyle, ShapeTheme,
};
use zcel_core::{EffectLooks, Picture};

use crate::charts::Node;

/// The most stops of a gradient and dashes of a line, and the most changes
/// to a colour, that are read: many times what Office writes. Every run a
/// list style speaks for is painted with them.
const MOST_STOPS: usize = 256;
const MOST_CHANGES: usize = 64;

/// Finds the image a relationship id names.
pub(crate) type Images<'a> = &'a mut dyn FnMut(&str) -> Option<Arc<Picture>>;

/// The theme's fonts, lines and fills, from its part.
pub(crate) fn theme(xml: &str) -> Option<ShapeTheme> {
    let root = Node::parse(xml)?;
    let elements = root.at(&["theme", "themeElements"])?;
    let mut out = ShapeTheme::default();
    let font = |which: &str| {
        elements
            .at(&["fontScheme", which, "latin"])?
            .attr("typeface")
            .filter(|f| !f.is_empty())
            .map(str::to_owned)
    };
    if let Some(font) = font("majorFont") {
        out.major = font;
    }
    if let Some(font) = font("minorFont") {
        out.minor = font;
    }
    if let Some(looks) = elements.child("fmtScheme").map(looks_of) {
        out.take(looks);
    }
    Some(out)
}

/// The lines and fills of the `a:fmtScheme` element `xml`.
pub(crate) fn effect_looks(xml: &str) -> Option<EffectLooks> {
    Some(looks_of(Node::parse(xml)?.child("fmtScheme")?))
}

fn looks_of(scheme: &Node) -> EffectLooks {
    let mut none = |_: &str| None;
    let mut fills = |name: &str| -> Vec<Fill> {
        let list = scheme.child(name).map_or(&[][..], |l| &l.children);
        let fills = list.iter().map(|f| {
            // A picture dyed in the colour asked for is drawn as that
            // colour; styles count it like any other.
            fill(f, &mut none).unwrap_or(Fill::Solid(ShapeColor {
                base: ColorBase::Asked,
                changes: Vec::new(),
            }))
        });
        fills.collect()
    };
    let (fills, backgrounds) = (fills("fillStyleLst"), fills("bgFillStyleLst"));
    let lines = scheme.child("lnStyleLst");
    EffectLooks {
        lines: lines.map_or_else(Vec::new, |l| l.all("ln").map(line).collect()),
        fills,
        backgrounds,
    }
}

/// The object an anchor holds, from the anchor's XML; `None` when it is
/// not one of the kinds read here.
pub(crate) fn read(anchor: &str, images: Images<'_>) -> Option<Object> {
    let root = Node::parse(anchor)?;
    let element = root.children.first()?;
    let mut found = Vec::new();
    for child in &element.children {
        member(child, images, &mut found);
    }
    let object = found.into_iter().next()?;
    (!matches!(object.kind, ObjectKind::Unknown(_))).then_some(object)
}

/// The frame of a chart an anchor holds: its name and its place.
pub(crate) fn frame(anchor: &str) -> Option<Object> {
    let root = Node::parse(anchor)?;
    let element = root.children.first()?.children.first()?;
    Some(object(element, &mut |_| None))
}

/// The shapes of a SmartArt diagram, from the drawing part Office saves
/// with one (`dsp:drawing`).
pub(super) fn read_diagram(xml: &str, images: Images<'_>) -> Option<Object> {
    let root = Node::parse(xml)?;
    let tree = root.at(&["drawing", "spTree"])?;
    let mut members = Vec::new();
    for child in &tree.children {
        if let Some(room) = child.child("txXfrm") {
            members.push(with_text_apart(object(child, images), place(room)));
        } else {
            member(child, images, &mut members);
        }
    }
    let object = Object {
        name: String::new(),
        description: None,
        hidden: false,
        place: Place::default(),
        kind: ObjectKind::Group {
            space: [0.; 4],
            fill: None,
            members,
        },
    };
    object.is_drawn().then_some(object)
}

/// A shape of a diagram, whose text has a place of its own, `room`. The
/// middle of that is where it is seen, with the shape turned; how it is
/// turned is besides the shape.
fn with_text_apart(mut object: Object, mut room: Place) -> Object {
    let own = object.place;
    // The group the two make is flipped and turned about its middle, which
    // brings the text back to where it is said to be.
    let middle = (own.x + own.w / 2., own.y + own.h / 2.);
    let (dx, dy) = (
        room.x + room.w / 2. - middle.0,
        room.y + room.h / 2. - middle.1,
    );
    let (sin, cos) = own.turn.to_radians().sin_cos();
    let mut back = (dx * cos + dy * sin, dy * cos - dx * sin);
    if own.flip_h {
        back.0 = -back.0;
    }
    if own.flip_v {
        back.1 = -back.1;
    }
    room.x = middle.0 + back.0 - room.w / 2.;
    room.y = middle.1 + back.1 - room.h / 2.;
    let level = Place {
        turn: 0.,
        flip_h: false,
        flip_v: false,
        ..own
    };
    let ObjectKind::Shape(shape) = &mut object.kind else {
        return object;
    };
    // A rectangle's text has all of it already; another form has a smaller
    // place for text within its box.
    let square = matches!(&shape.geometry, Geometry::Preset { name, .. } if name == "rect");
    if room == level && square {
        return object;
    }
    let Some(text) = shape.text.take() else {
        return object;
    };
    let words = Object {
        name: String::new(),
        description: None,
        hidden: false,
        place: room,
        kind: ObjectKind::Shape(Box::new(Shape {
            fill: Some(Fill::None),
            line: LineLook {
                fill: Some(Fill::None),
                ..LineLook::default()
            },
            // Its text takes the style's font and colour.
            style: shape.style.clone(),
            text: Some(text),
            ..Shape::default()
        })),
    };
    object.place = level;
    Object {
        name: String::new(),
        description: None,
        hidden: object.hidden,
        place: own,
        kind: ObjectKind::Group {
            space: [own.x, own.y, own.w, own.h],
            fill: None,
            members: vec![object, words],
        },
    }
}

fn number(node: &Node, key: &str) -> Option<f64> {
    // The words for infinity and for no number are read as numbers too.
    let value: f64 = node.attr(key)?.trim().parse().ok()?;
    value.is_finite().then_some(value)
}

fn flag(node: &Node, key: &str) -> Option<bool> {
    node.attr(key).map(|v| matches!(v, "1" | "true" | "on"))
}

/// A share written in thousandths of a percent, or with a percent sign.
fn share(value: &str) -> Option<f64> {
    let share = match value.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f64>().ok()? / 100.,
        None => value.trim().parse::<f64>().ok()? / 100_000.,
    };
    share.is_finite().then_some(share)
}

fn share_of(node: &Node, key: &str) -> Option<f64> {
    share(node.attr(key)?)
}

/// An angle in degrees, written in their 60000ths.
fn degrees(node: &Node, key: &str) -> Option<f64> {
    Some(number(node, key)? / 60_000.)
}

fn object(node: &Node, images: Images<'_>) -> Object {
    let props = node
        .children
        .iter()
        .find(|c| c.name.starts_with("nv"))
        .and_then(|nv| nv.child("cNvPr"));
    let unknown = || ObjectKind::Unknown(node.name.as_str().into());
    let (xfrm, kind) = match node.name.as_str() {
        "grpSp" => {
            let look = node.child("grpSpPr");
            let xfrm = look.and_then(|p| p.child("xfrm"));
            let space = xfrm.map_or([0.; 4], |x| {
                let of = |child: &str, key: &str| {
                    x.child(child).and_then(|c| number(c, key)).unwrap_or(0.)
                };
                [
                    of("chOff", "x"),
                    of("chOff", "y"),
                    of("chExt", "cx"),
                    of("chExt", "cy"),
                ]
            });
            let fill = look.and_then(|p| p.children.iter().find_map(|c| fill(c, images)));
            let mut members = Vec::new();
            for child in &node.children {
                member(child, images, &mut members);
            }
            (
                xfrm,
                ObjectKind::Group {
                    space,
                    fill,
                    members,
                },
            )
        }
        "sp" | "cxnSp" | "pic" => {
            let look = node.child("spPr");
            (
                look.and_then(|p| p.child("xfrm")),
                shape(node, look, images).map_or_else(unknown, |s| ObjectKind::Shape(Box::new(s))),
            )
        }
        _ => (node.child("xfrm"), unknown()),
    };
    Object {
        name: props
            .and_then(|p| p.attr("name"))
            .unwrap_or_default()
            .to_owned(),
        description: props
            .and_then(|p| p.attr("descr"))
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        hidden: props.and_then(|p| flag(p, "hidden")).unwrap_or(false),
        place: xfrm.map(place).unwrap_or_default(),
        kind,
    }
}

/// Reads what is in a group: an object, or a choice of ways to write one.
fn member(node: &Node, images: Images<'_>, out: &mut Vec<Object>) {
    match node.name.as_str() {
        "sp" | "cxnSp" | "pic" | "grpSp" | "graphicFrame" | "contentPart" => {
            out.push(object(node, images));
        }
        "AlternateContent" => {
            // The first way with something to draw.
            for way in &node.children {
                let mut found = Vec::new();
                for child in &way.children {
                    member(child, images, &mut found);
                }
                if found.iter().any(Object::is_drawn) {
                    out.append(&mut found);
                    return;
                }
            }
        }
        _ => {}
    }
}

fn place(xfrm: &Node) -> Place {
    let of = |child: &str, key: &str| xfrm.child(child).and_then(|c| number(c, key)).unwrap_or(0.);
    Place {
        x: of("off", "x"),
        y: of("off", "y"),
        w: of("ext", "cx"),
        h: of("ext", "cy"),
        turn: degrees(xfrm, "rot").unwrap_or(0.),
        flip_h: flag(xfrm, "flipH").unwrap_or(false),
        flip_v: flag(xfrm, "flipV").unwrap_or(false),
    }
}

fn shape(node: &Node, look: Option<&Node>, images: Images<'_>) -> Option<Shape> {
    let mut out = Shape {
        geometry: look.and_then(geometry).unwrap_or_default(),
        fill: look.and_then(|p| p.children.iter().find_map(|c| fill(c, images))),
        line: look
            .and_then(|p| p.child("ln"))
            .map(line)
            .unwrap_or_default(),
        style: node.child("style").map(style),
        text: node.child("txBody").map(body),
        link: node
            .attr("textlink")
            .filter(|f| !f.is_empty())
            .map(str::to_owned),
        effects: look
            .and_then(|p| p.child("effectLst"))
            .map(effects)
            .unwrap_or_default(),
        behind: None,
        is_picture: node.name == "pic",
        is_text_box: node
            .at(&["nvSpPr", "cNvSpPr"])
            .and_then(|p| flag(p, "txBox"))
            .unwrap_or(false),
        tilt: look.and_then(tilt).unwrap_or(0.),
    };
    if out.is_picture {
        out.behind = out.fill.take();
        // A picture that cannot be read is not drawn at all.
        out.fill = Some(Fill::Picture(picture_fill(
            node.child("blipFill")?,
            images,
        )?));
    }
    Some(out)
}

/// How far a camera looking straight on is turned about the way it looks,
/// as the shape shows then: the other way. Any other camera sees the shape
/// in perspective, which is not drawn.
fn tilt(look: &Node) -> Option<f64> {
    let camera = look.at(&["scene3d", "camera"])?;
    let rot = camera.child("rot")?;
    let level = |key: &str| number(rot, key).unwrap_or(0.) == 0.;
    (camera.attr("prst") == Some("orthographicFront") && level("lat") && level("lon"))
        .then(|| degrees(rot, "rev").map(|v| -v))
        .flatten()
}

/// The effects in `xml`, the elements an `effectLst` holds.
pub(super) fn effects_in(xml: &str) -> Effects {
    Node::parse(&format!("<effectLst>{xml}</effectLst>"))
        .as_ref()
        .and_then(|root| root.child("effectLst"))
        .map(effects)
        .unwrap_or_default()
}

/// The effects drawn; the others are only kept in the file.
fn effects(list: &Node) -> Effects {
    let length = |of: &Node, key: &str| number(of, key).unwrap_or(0.);
    let scale = |of: &Node| ["sx", "sy"].map(|k| share_of(of, k).unwrap_or(1.)).into();
    let skew = |of: &Node| ["kx", "ky"].map(|k| degrees(of, k).unwrap_or(0.)).into();
    let fixed = |of: &Node| {
        let word = of.attr("algn").unwrap_or("b");
        let across = match word {
            "l" | "tl" | "bl" => 0.,
            "r" | "tr" | "br" => 1.,
            _ => 0.5,
        };
        let down = match word {
            "t" | "tl" | "tr" => 0.,
            "b" | "bl" | "br" => 1.,
            _ => 0.5,
        };
        (across, down)
    };
    let shadow = |name: &str| {
        let of = list.child(name)?;
        Some(Shadow {
            color: of.children.iter().find_map(color)?,
            blur: length(of, "blurRad"),
            distance: length(of, "dist"),
            way: degrees(of, "dir").unwrap_or(0.),
            scale: scale(of),
            skew: skew(of),
            fixed: fixed(of),
            turns: flag(of, "rotWithShape").unwrap_or(true),
        })
    };
    let share = |of: &Node, key: &str, default: f64| share_of(of, key).unwrap_or(default);
    Effects {
        shadow: shadow("outerShdw"),
        inner: shadow("innerShdw"),
        glow: list
            .child("glow")
            .and_then(|g| Some((length(g, "rad"), g.children.iter().find_map(color)?))),
        soft: list.child("softEdge").map(|s| length(s, "rad")),
        reflection: list.child("reflection").map(|r| Reflection {
            blur: length(r, "blurRad"),
            distance: length(r, "dist"),
            way: degrees(r, "dir").unwrap_or(0.),
            from: (share(r, "stA", 1.), share(r, "stPos", 0.)),
            to: (share(r, "endA", 0.), share(r, "endPos", 1.)),
            scale: scale(r),
            skew: skew(r),
            fixed: fixed(r),
            turns: flag(r, "rotWithShape").unwrap_or(true),
        }),
    }
}

/// What a picture's image was made with, from the one beside it.
fn made_with(blip: &Node) -> Vec<PictureEffect> {
    let lists = blip.all("extLst").flat_map(|l| l.all("ext"));
    let layers = lists.filter_map(|ext| ext.at(&["imgProps", "imgLayer"]));
    let effects = layers.flat_map(|layer| layer.all("imgEffect"));
    effects
        .filter(|e| flag(e, "visible").unwrap_or(true))
        .filter_map(|e| e.children.first())
        .map(effect)
        .collect()
}

/// The effect that an element in an `a14:imgEffect` is.
pub(super) fn effect(node: &Node) -> PictureEffect {
    let share = |key: &str, or: f64| share_of(node, key).unwrap_or(or);
    match &*node.name {
        "backgroundRemoval" => PictureEffect::NoBackground,
        "sharpenSoften" => PictureEffect::Sharpen(share("amount", 0.)),
        "colorTemperature" => {
            let kelvins = number(node, "colorTemp");
            PictureEffect::Temperature(kelvins.unwrap_or(PictureEffect::DAYLIGHT))
        }
        "saturation" => PictureEffect::Saturation(share("sat", 1.)),
        "brightnessContrast" => PictureEffect::Light {
            bright: share("bright", 0.),
            contrast: share("contrast", 0.),
        },
        name => PictureEffect::Artistic {
            name: name.to_owned(),
            values: node
                .attrs
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.parse().ok()?)))
                .collect(),
        },
    }
}

/// What a picture's colours are put through.
fn tones(blip: &Node) -> Vec<Tone> {
    let mut out = Vec::new();
    for child in &blip.children {
        let mut colors = child.children.iter().filter_map(color);
        out.extend(match child.name.as_str() {
            "lum" => Some(Tone::Light {
                bright: share_of(child, "bright").unwrap_or(0.),
                contrast: share_of(child, "contrast").unwrap_or(0.),
            }),
            "grayscl" => Some(Tone::Gray),
            "biLevel" => Some(Tone::TwoLevel(share_of(child, "thresh").unwrap_or(0.5))),
            "duotone" => colors
                .next()
                .zip(colors.next())
                .map(|(dark, light)| Tone::Duotone(dark, light)),
            "clrChange" => {
                let of = |name: &str| child.child(name)?.children.iter().find_map(color);
                of("clrFrom")
                    .zip(of("clrTo"))
                    .map(|(from, to)| Tone::Instead { from, to })
            }
            _ => None,
        });
    }
    out
}

fn geometry(look: &Node) -> Option<Geometry> {
    if let Some(preset) = look.child("prstGeom") {
        return Some(Geometry::Preset {
            name: preset.attr("prst")?.to_owned(),
            adjusts: adjusts(preset),
        });
    }
    let custom = look.child("custGeom")?;
    let word = |node: &Node, key: &str| node.attr(key).unwrap_or("0").to_owned();
    let point = |node: &Node| [word(node, "x"), word(node, "y")];
    let paths = custom
        .child("pathLst")
        .into_iter()
        .flat_map(|l| l.all("path"))
        .map(|path| PathDef {
            width: number(path, "w").filter(|w| *w > 0.),
            height: number(path, "h").filter(|h| *h > 0.),
            fill: match path.attr("fill") {
                Some("none") => PathFill::None,
                Some("lighten") => PathFill::Lighten,
                Some("lightenLess") => PathFill::LightenLess,
                Some("darken") => PathFill::Darken,
                Some("darkenLess") => PathFill::DarkenLess,
                _ => PathFill::Norm,
            },
            stroke: flag(path, "stroke").unwrap_or(true),
            commands: path
                .children
                .iter()
                .filter_map(|step| {
                    let mut points = step.all("pt").map(point);
                    let mut next = || points.next();
                    Some(match step.name.as_str() {
                        "moveTo" => Command::Move(next()?),
                        "lnTo" => Command::Line(next()?),
                        "close" => Command::Close,
                        "arcTo" => Command::Arc([
                            word(step, "wR"),
                            word(step, "hR"),
                            word(step, "stAng"),
                            word(step, "swAng"),
                        ]),
                        "quadBezTo" => {
                            let ([a, b], [c, d]) = (next()?, next()?);
                            Command::Quad([a, b, c, d])
                        }
                        "cubicBezTo" => {
                            let ([a, b], [c, d], [e, f]) = (next()?, next()?, next()?);
                            Command::Cubic([a, b, c, d, e, f])
                        }
                        _ => return None,
                    })
                })
                .collect(),
        })
        .collect();
    let guides = custom
        .child("gdLst")
        .into_iter()
        .flat_map(|l| l.all("gd"))
        .filter_map(|gd| {
            let mut words = gd.attr("fmla")?.split_whitespace();
            Some(Guide {
                name: gd.attr("name")?.to_owned(),
                op: words.next()?.to_owned(),
                args: words.map(str::to_owned).collect(),
            })
        })
        .collect();
    let sites = custom
        .child("cxnLst")
        .into_iter()
        .flat_map(|l| l.all("cxn"))
        .filter_map(|cxn| {
            Some(Site {
                angle: word(cxn, "ang"),
                at: point(cxn.child("pos")?),
            })
        })
        .collect();
    Some(Geometry::Custom(Arc::new(Definition {
        adjusts: adjusts(custom),
        guides,
        text: custom
            .child("rect")
            .map(|r| ["l", "t", "r", "b"].map(|k| r.attr(k)))
            .and_then(|[l, t, r, b]| Some([l?, t?, r?, b?].map(str::to_owned))),
        sites,
        grips: Vec::new(),
        paths,
    })))
}

fn adjusts(geometry: &Node) -> Vec<(String, f64)> {
    geometry
        .child("avLst")
        .into_iter()
        .flat_map(|l| l.all("gd"))
        .filter_map(|gd| {
            let value = gd.attr("fmla")?.trim().strip_prefix("val")?;
            Some((gd.attr("name")?.to_owned(), value.trim().parse().ok()?))
        })
        .filter(|(_, value): &(String, f64)| value.is_finite())
        .collect()
}

/// The fill an element is, if it is one.
pub(crate) fn fill(node: &Node, images: Images<'_>) -> Option<Fill> {
    Some(match node.name.as_str() {
        "noFill" => Fill::None,
        "grpFill" => Fill::Group,
        "solidFill" => Fill::Solid(node.children.iter().find_map(color)?),
        "gradFill" => Fill::Gradient(gradient(node)?),
        "blipFill" => picture_fill(node, images).map_or(Fill::None, Fill::Picture),
        "pattFill" => {
            let of = |name: &str, default: u32| {
                node.child(name)
                    .and_then(|c| c.children.iter().find_map(color))
                    .unwrap_or(ShapeColor::rgb(default))
            };
            Fill::Pattern {
                name: node.attr("prst").unwrap_or("pct50").to_owned(),
                ink: of("fgClr", 0),
                ground: of("bgClr", 0xff_ffff),
            }
        }
        _ => return None,
    })
}

fn gradient(node: &Node) -> Option<Gradient> {
    let mut stops: Vec<(f64, ShapeColor)> = node
        .child("gsLst")?
        .all("gs")
        .take(MOST_STOPS)
        .filter_map(|gs| {
            Some((
                share_of(gs, "pos")?.clamp(0., 1.),
                gs.children.iter().find_map(color)?,
            ))
        })
        .collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    if stops.is_empty() {
        return None;
    }
    let way = if let Some(path) = node.child("path") {
        let to = path.child("fillToRect");
        let side = |key: &str| to.and_then(|r| share_of(r, key)).unwrap_or(0.);
        let focus = [side("l"), side("t"), 1. - side("r"), 1. - side("b")];
        match path.attr("path") {
            Some("circle") => GradientWay::Circle(focus),
            Some("shape") => GradientWay::Outline(focus),
            _ => GradientWay::Rect(focus),
        }
    } else {
        let lin = node.child("lin");
        GradientWay::Linear {
            angle: lin.and_then(|l| degrees(l, "ang")).unwrap_or(0.),
            scaled: lin.and_then(|l| flag(l, "scaled")).unwrap_or(false),
        }
    };
    Some(Gradient {
        stops,
        way,
        turns: flag(node, "rotWithShape").unwrap_or(true),
    })
}

fn picture_fill(node: &Node, images: Images<'_>) -> Option<PictureFill> {
    let blip = node.child("blip")?;
    // One both kept and linked shows what is kept.
    let named = [blip.attr("embed"), blip.attr("link")];
    let (rel, picture) = named
        .into_iter()
        .flatten()
        .find_map(|rel| Some((rel, images(rel)?)))?;
    let sides = |of: Option<&Node>| {
        ["l", "t", "r", "b"].map(|k| of.and_then(|r| share_of(r, k)).unwrap_or(0.))
    };
    let lay = match node.child("tile") {
        Some(tile) => PictureLay::Tile {
            offset: (
                number(tile, "tx").unwrap_or(0.),
                number(tile, "ty").unwrap_or(0.),
            ),
            scale: (
                share_of(tile, "sx").unwrap_or(1.),
                share_of(tile, "sy").unwrap_or(1.),
            ),
        },
        None => PictureLay::Stretch(sides(node.at(&["stretch", "fillRect"]))),
    };
    Some(PictureFill {
        picture,
        rel: rel.into(),
        crop: sides(node.child("srcRect")),
        lay,
        alpha: blip
            .child("alphaModFix")
            .and_then(|a| share_of(a, "amt"))
            .unwrap_or(1.) as f32,
        tones: tones(blip),
        effects: made_with(blip),
    })
}

pub(crate) fn line(node: &Node) -> LineLook {
    let head = |name: &str| {
        let end = node.child(name)?;
        let size = |key: &str| match end.attr(key) {
            Some("sm") => 0,
            Some("lg") => 2,
            _ => 1,
        };
        Some(Head {
            kind: match end.attr("type")? {
                "triangle" => HeadKind::Triangle,
                "stealth" => HeadKind::Stealth,
                "diamond" => HeadKind::Diamond,
                "oval" => HeadKind::Oval,
                "arrow" => HeadKind::Open,
                _ => return None,
            },
            width: size("w"),
            length: size("len"),
        })
    };
    let mut none = |_: &str| None;
    LineLook {
        width: number(node, "w"),
        fill: node.children.iter().find_map(|c| fill(c, &mut none)),
        dash: node
            .child("prstDash")
            .and_then(|d| Some(Dash::Preset(d.attr("val")?.to_owned())))
            .or_else(|| {
                let dashes = node.child("custDash")?;
                Some(Dash::Custom(
                    dashes
                        .all("ds")
                        .take(MOST_STOPS)
                        .flat_map(|ds| ["d", "sp"].map(|k| share_of(ds, k).unwrap_or(1.)))
                        .collect(),
                ))
            }),
        cap: node.attr("cap").map(|cap| match cap {
            "rnd" => Cap::Round,
            "sq" => Cap::Square,
            _ => Cap::Flat,
        }),
        join: node.children.iter().find_map(|c| match c.name.as_str() {
            "round" => Some(Join::Round),
            "bevel" => Some(Join::Bevel),
            "miter" => Some(Join::Miter),
            _ => None,
        }),
        compound: node.attr("cmpd").map(|kind| match kind {
            "dbl" => Compound::Double,
            "thickThin" => Compound::ThickThin,
            "thinThick" => Compound::ThinThick,
            "tri" => Compound::Triple,
            _ => Compound::Single,
        }),
        start: head("headEnd"),
        end: head("tailEnd"),
    }
}

fn style(node: &Node) -> ShapeStyle {
    let look = |name: &str| {
        let part = node.child(name);
        (
            part.and_then(|n| n.attr("idx"))
                .and_then(|i| i.parse().ok())
                .unwrap_or(0),
            part.and_then(|n| n.children.iter().find_map(color))
                .unwrap_or(ShapeColor::rgb(0)),
        )
    };
    let font = node.child("fontRef");
    ShapeStyle {
        line: look("lnRef"),
        fill: look("fillRef"),
        heading: font.and_then(|f| f.attr("idx")) == Some("major"),
        text: font.and_then(|f| f.children.iter().find_map(color)),
    }
}

/// The colour an element is, if it is one.
fn color(node: &Node) -> Option<ShapeColor> {
    let base = match node.name.as_str() {
        "schemeClr" => match node.attr("val")? {
            "phClr" => ColorBase::Asked,
            name => ColorBase::Theme(match name {
                "lt1" | "bg1" => 0,
                "dk1" | "tx1" => 1,
                "lt2" | "bg2" => 2,
                "dk2" | "tx2" => 3,
                "hlink" => 10,
                "folHlink" => 11,
                accent => {
                    accent
                        .strip_prefix("accent")?
                        .parse::<u8>()
                        .ok()
                        .filter(|n| (1..=6).contains(n))?
                        + 3
                }
            }),
        },
        "srgbClr" => ColorBase::Rgb(u32::from_str_radix(node.attr("val")?, 16).ok()?),
        "sysClr" => ColorBase::Rgb(
            node.attr("lastClr")
                .and_then(|v| u32::from_str_radix(v, 16).ok())
                .unwrap_or(if node.attr("val") == Some("window") {
                    0xff_ffff
                } else {
                    0
                }),
        ),
        "scrgbClr" => {
            // Shares of light, not of the numbers screens take.
            let part = |key: &str| {
                let light = share_of(node, key).unwrap_or(0.).clamp(0., 1.);
                let v = if light <= 0.003_130_8 {
                    light * 12.92
                } else {
                    1.055 * light.powf(1. / 2.4) - 0.055
                };
                (v * 255.).round() as u32
            };
            ColorBase::Rgb(part("r") << 16 | part("g") << 8 | part("b"))
        }
        "prstClr" => ColorBase::Rgb(named(node.attr("val")?)?),
        "hslClr" => {
            let color = ShapeColor {
                base: ColorBase::Rgb(0xff_0000),
                changes: vec![
                    ColorChange::Hue(degrees(node, "hue")?),
                    ColorChange::Sat(share_of(node, "sat")?),
                    ColorChange::Lum(share_of(node, "lum")?),
                ],
            };
            let rgb = color.resolve(&[], zcel_core::shape::color::Rgba::BLACK).rgb;
            ColorBase::Rgb(rgb)
        }
        _ => return None,
    };
    let changes = node
        .children
        .iter()
        .filter_map(|c| {
            let v = || share_of(c, "val");
            let angle = || degrees(c, "val");
            Some(match c.name.as_str() {
                "tint" => ColorChange::Tint(v()?),
                "shade" => ColorChange::Shade(v()?),
                "lumMod" => ColorChange::LumMod(v()?),
                "lumOff" => ColorChange::LumOff(v()?),
                "lum" => ColorChange::Lum(v()?),
                "satMod" => ColorChange::SatMod(v()?),
                "satOff" => ColorChange::SatOff(v()?),
                "sat" => ColorChange::Sat(v()?),
                "hueMod" => ColorChange::HueMod(v()?),
                "hueOff" => ColorChange::HueOff(angle()?),
                "hue" => ColorChange::Hue(angle()?),
                "alpha" => ColorChange::Alpha(v()?),
                "alphaMod" => ColorChange::AlphaMod(v()?),
                "alphaOff" => ColorChange::AlphaOff(v()?),
                "gray" => ColorChange::Gray,
                "inv" => ColorChange::Inverse,
                "comp" => ColorChange::Complement,
                _ => return None,
            })
        })
        .take(MOST_CHANGES)
        .collect();
    Some(ShapeColor { base, changes })
}

pub(super) fn body(node: &Node) -> TextBody {
    let none = Node::default();
    let props = node.child("bodyPr").unwrap_or(&none);
    let list = node.child("lstStyle").unwrap_or(&none);
    let inset = |key: &str, default: i64| number(props, key).map_or(default, |v| v.round() as i64);
    let fit = props.child("normAutofit");
    TextBody {
        paragraphs: {
            let mut levels = Default::default();
            let paragraphs = node.all("p").map(|p| paragraph(p, list, &mut levels));
            paragraphs.collect()
        },
        insets: [
            inset("lIns", 91_440),
            inset("tIns", 45_720),
            inset("rIns", 91_440),
            inset("bIns", 45_720),
        ],
        anchor: match props.attr("anchor") {
            Some("ctr") => TextAnchor::Middle,
            Some("b") => TextAnchor::Bottom,
            _ => TextAnchor::Top,
        },
        centered: flag(props, "anchorCtr").unwrap_or(false),
        way: match props.attr("vert") {
            Some("vert" | "eaVert") => TextWay::Down,
            Some("vert270") => TextWay::Up,
            Some("wordArtVert" | "wordArtVertRtl" | "mongolianVert") => TextWay::Stacked,
            _ => TextWay::Across,
        },
        wrap: props.attr("wrap") != Some("none"),
        fit: match (fit, props.child("spAutoFit")) {
            (Some(_), _) => TextFit::Shrink,
            (None, Some(_)) => TextFit::Grow,
            (None, None) => TextFit::None,
        },
        font_scale: fit.and_then(|f| share_of(f, "fontScale")).unwrap_or(1.),
        line_scale: 1.
            - fit
                .and_then(|f| share_of(f, "lnSpcReduction"))
                .unwrap_or(0.),
        columns: number(props, "numCol").map_or(1, |n| n.clamp(1., 16.) as u32),
        column_gap: inset("spcCol", 0),
        clip_down: matches!(props.attr("vertOverflow"), Some("clip" | "ellipsis")),
        clip_across: props.attr("horzOverflow") == Some("clip"),
        turned: degrees(props, "rot").unwrap_or(0.),
        upright: flag(props, "upright").unwrap_or(false),
        warp: props.child("prstTxWarp").and_then(warp),
    }
}

/// The transform of a text, but for the ones that change nothing.
fn warp(node: &Node) -> Option<Warp> {
    let name = node.attr("prst").filter(|n| *n != "textNoShape")?;
    Some(Warp {
        name: name.to_owned(),
        adjusts: adjusts(node),
    })
}

/// How the text of each level begins to look, by the list style.
type Levels = [Option<RunLook>; 9];

/// Reads a paragraph. What `list` says of its level is read once and kept
/// in `levels`: any number of paragraphs may take it.
fn paragraph(node: &Node, list: &Node, levels: &mut Levels) -> Paragraph {
    let own = node.child("pPr");
    let level = own.and_then(|p| number(p, "lvl")).unwrap_or(0.);
    let level = level.clamp(0., 8.) as usize;
    let level_props = format!("lvl{}pPr", level + 1);
    // What the list style says of the level, then the paragraph itself.
    let of_list = [list.child("defPPr"), list.child(&level_props)];
    let look_of = |props: Option<&Node>, look: &mut RunLook| {
        if let Some(run) = props.and_then(|p| p.child("defRPr")) {
            run_look(run, look);
        }
    };
    let mut look = levels[level]
        .get_or_insert_with(|| {
            let mut look = RunLook::default();
            of_list.iter().for_each(|props| look_of(*props, &mut look));
            look
        })
        .clone();
    look_of(own, &mut look);
    let said = of_list.into_iter().chain([own]).flatten();
    let mut out = Paragraph::default();
    for props in said {
        match props.attr("algn") {
            Some("l") => out.align = TextAlign::Left,
            Some("ctr") => out.align = TextAlign::Center,
            Some("r") => out.align = TextAlign::Right,
            Some("just" | "justLow") => out.align = TextAlign::Justify,
            Some("dist" | "thaiDist") => out.align = TextAlign::Distribute,
            _ => {}
        }
        for (key, to) in [
            ("marL", &mut out.left),
            ("marR", &mut out.right),
            ("indent", &mut out.first),
        ] {
            if let Some(v) = number(props, key) {
                *to = v.round() as i64;
            }
        }
        for (key, to) in [
            ("lnSpc", &mut out.line),
            ("spcBef", &mut out.before),
            ("spcAft", &mut out.after),
        ] {
            let Some(space) = props.child(key) else {
                continue;
            };
            if let Some(v) = space.child("spcPct").and_then(|s| share_of(s, "val")) {
                *to = Spacing::Share(v);
            } else if let Some(v) = space.child("spcPts").and_then(|s| number(s, "val")) {
                *to = Spacing::Points(v / 100.);
            }
        }
        for child in &props.children {
            match child.name.as_str() {
                "buNone" => out.bullet = None,
                "buChar" => {
                    out.bullet = child.attr("char").map(|c| Bullet::Char(c.to_owned()));
                }
                "buAutoNum" => {
                    out.bullet = Some(Bullet::Number(
                        child.attr("type").unwrap_or("arabicPeriod").to_owned(),
                        number(child, "startAt").unwrap_or(1.) as u32,
                    ));
                }
                "buFont" => out.bullet_font = child.attr("typeface").map(str::to_owned),
                _ => {}
            }
        }
    }
    out.runs = node
        .children
        .iter()
        .filter_map(|run| {
            let mut look = look.clone();
            let text = match run.name.as_str() {
                // A mark of an equation would be taken for one.
                "r" | "fld" => zcel_core::math::edit::cleaned(&run.child("t")?.text),
                "br" => "\n".to_owned(),
                // An equation (`a14:m`), in the look of its first run.
                "m" => {
                    let equation = super::equations::read(run)?;
                    if let Some(props) = super::equations::look(run) {
                        run_look(props, &mut look);
                    }
                    return Some(TextRun {
                        text: zcel_core::math::linear::zone(&equation),
                        look,
                        math: Some(Arc::new(equation)),
                    });
                }
                _ => return None,
            };
            if let Some(props) = run.child("rPr") {
                run_look(props, &mut look);
            }
            Some(TextRun {
                text,
                look,
                math: None,
            })
        })
        .collect();
    out.end = look;
    if let Some(props) = node.child("endParaRPr") {
        run_look(props, &mut out.end);
    }
    out
}

/// Sets what `props` says of a run's look.
fn run_look(props: &Node, look: &mut RunLook) {
    if let Some(size) = number(props, "sz") {
        look.size = size / 100.;
    }
    if let Some(bold) = flag(props, "b") {
        look.bold = bold;
    }
    if let Some(italic) = flag(props, "i") {
        look.italic = italic;
    }
    if props.child("hlinkClick").is_some() {
        look.color = Some(ShapeColor::theme(10));
        look.underline = Underline::Single;
    }
    match props.attr("u") {
        None => {}
        Some("none") => look.underline = Underline::None,
        Some("dbl" | "wavyDbl") => look.underline = Underline::Double,
        Some(_) => look.underline = Underline::Single,
    }
    if let Some(strike) = props.attr("strike") {
        look.strike = strike != "noStrike";
    }
    if let Some(raised) = share_of(props, "baseline") {
        look.raised = raised;
    }
    if let Some(spacing) = number(props, "spc") {
        look.spacing = spacing / 100.;
    }
    if let Some(capitals) = props.attr("cap") {
        look.capitals = capitals == "all";
    }
    if let Some(family) = props.child("latin").and_then(|f| f.attr("typeface")) {
        look.family = Some(family.to_owned());
    }
    // Where text in many colours is drawn in one, it is the first.
    let mut none = |_: &str| None;
    let painted = props.children.iter().find_map(|c| fill(c, &mut none));
    if painted.is_some() {
        look.fill = painted.clone().map(Arc::new);
    }
    if let Some(outline) = props.child("ln").map(line) {
        look.outline = Some(Arc::new(outline));
    }
    if let Some(list) = props.child("effectLst") {
        // Letters have no soft edges.
        look.effects = Effects {
            soft: None,
            ..effects(list)
        };
    }
    match painted {
        Some(Fill::Solid(color)) => look.color = Some(color),
        Some(Fill::Gradient(gradient)) => {
            look.color = gradient.stops.into_iter().next().map(|(_, c)| c);
        }
        Some(Fill::Pattern { ink, .. }) => look.color = Some(ink),
        Some(Fill::None) => {
            look.color = Some(ShapeColor {
                base: ColorBase::Rgb(0),
                changes: vec![ColorChange::Alpha(0.)],
            });
        }
        _ => {}
    }
}

/// A colour by the name DrawingML gives it: the web's names, some of them
/// shortened (`dkBlue`, `medOrchid`).
fn named(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let long = [("dk", "dark"), ("lt", "light"), ("med", "medium")]
        .iter()
        .find_map(|(short, long)| {
            let rest = lower.strip_prefix(short)?;
            (!lower.starts_with(long)).then(|| format!("{long}{rest}"))
        })
        .unwrap_or(lower)
        .replace("grey", "gray");
    NAMED
        .binary_search_by(|(n, _)| (*n).cmp(long.as_str()))
        .ok()
        .map(|i| NAMED[i].1)
}

/// The web's colours, by name.
#[rustfmt::skip]
const NAMED: [(&str, u32); 140] = [
    ("aliceblue", 0xF0F8FF), ("antiquewhite", 0xFAEBD7), ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4), ("azure", 0xF0FFFF), ("beige", 0xF5F5DC), ("bisque", 0xFFE4C4),
    ("black", 0x000000), ("blanchedalmond", 0xFFEBCD), ("blue", 0x0000FF),
    ("blueviolet", 0x8A2BE2), ("brown", 0xA52A2A), ("burlywood", 0xDEB887),
    ("cadetblue", 0x5F9EA0), ("chartreuse", 0x7FFF00), ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50), ("cornflowerblue", 0x6495ED), ("cornsilk", 0xFFF8DC),
    ("crimson", 0xDC143C), ("cyan", 0x00FFFF), ("darkblue", 0x00008B), ("darkcyan", 0x008B8B),
    ("darkgoldenrod", 0xB8860B), ("darkgray", 0xA9A9A9), ("darkgreen", 0x006400),
    ("darkkhaki", 0xBDB76B), ("darkmagenta", 0x8B008B), ("darkolivegreen", 0x556B2F),
    ("darkorange", 0xFF8C00), ("darkorchid", 0x9932CC), ("darkred", 0x8B0000),
    ("darksalmon", 0xE9967A), ("darkseagreen", 0x8FBC8F), ("darkslateblue", 0x483D8B),
    ("darkslategray", 0x2F4F4F), ("darkturquoise", 0x00CED1), ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493), ("deepskyblue", 0x00BFFF), ("dimgray", 0x696969),
    ("dodgerblue", 0x1E90FF), ("firebrick", 0xB22222), ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22), ("fuchsia", 0xFF00FF), ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF), ("gold", 0xFFD700), ("goldenrod", 0xDAA520), ("gray", 0x808080),
    ("green", 0x008000), ("greenyellow", 0xADFF2F), ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4), ("indianred", 0xCD5C5C), ("indigo", 0x4B0082), ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C), ("lavender", 0xE6E6FA), ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00), ("lemonchiffon", 0xFFFACD), ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080), ("lightcyan", 0xE0FFFF), ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3), ("lightgreen", 0x90EE90), ("lightpink", 0xFFB6C1),
    ("lightsalmon", 0xFFA07A), ("lightseagreen", 0x20B2AA), ("lightskyblue", 0x87CEFA),
    ("lightslategray", 0x778899), ("lightsteelblue", 0xB0C4DE), ("lightyellow", 0xFFFFE0),
    ("lime", 0x00FF00), ("limegreen", 0x32CD32), ("linen", 0xFAF0E6), ("magenta", 0xFF00FF),
    ("maroon", 0x800000), ("mediumaquamarine", 0x66CDAA), ("mediumblue", 0x0000CD),
    ("mediumorchid", 0xBA55D3), ("mediumpurple", 0x9370DB), ("mediumseagreen", 0x3CB371),
    ("mediumslateblue", 0x7B68EE), ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC), ("mediumvioletred", 0xC71585), ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA), ("mistyrose", 0xFFE4E1), ("moccasin", 0xFFE4B5),
    ("navajowhite", 0xFFDEAD), ("navy", 0x000080), ("oldlace", 0xFDF5E6), ("olive", 0x808000),
    ("olivedrab", 0x6B8E23), ("orange", 0xFFA500), ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6), ("palegoldenrod", 0xEEE8AA), ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE), ("palevioletred", 0xDB7093), ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9), ("peru", 0xCD853F), ("pink", 0xFFC0CB), ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6), ("purple", 0x800080), ("red", 0xFF0000), ("rosybrown", 0xBC8F8F),
    ("royalblue", 0x4169E1), ("saddlebrown", 0x8B4513), ("salmon", 0xFA8072),
    ("sandybrown", 0xF4A460), ("seagreen", 0x2E8B57), ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D), ("silver", 0xC0C0C0), ("skyblue", 0x87CEEB), ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090), ("snow", 0xFFFAFA), ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4), ("tan", 0xD2B48C), ("teal", 0x008080), ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347), ("turquoise", 0x40E0D0), ("violet", 0xEE82EE), ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF), ("whitesmoke", 0xF5F5F5), ("yellow", 0xFFFF00),
    ("yellowgreen", 0x9ACD32),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads an object as an anchor holds it.
    fn read(xml: &str, images: Images<'_>) -> Option<Object> {
        super::read(
            &format!("<xdr:oneCellAnchor>{xml}</xdr:oneCellAnchor>"),
            images,
        )
    }

    /// As many groups in one another as are read at all, on the stack a
    /// test has, and more.
    #[test]
    fn groups_nested_without_end_are_not_read() {
        let nested = |depth: usize| {
            format!(
                "{}<xdr:sp><xdr:spPr/></xdr:sp>{}",
                "<xdr:grpSp>".repeat(depth),
                "</xdr:grpSp>".repeat(depth)
            )
        };
        assert!(read(&nested(300_000), &mut |_| None).is_none());
        assert!(read(&nested(super::super::MAX_NESTING - 3), &mut |_| None).is_some());
    }

    fn read_shape(xml: &str) -> Shape {
        match read(xml, &mut |_| None).unwrap().kind {
            ObjectKind::Shape(shape) => *shape,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_shape_is_read_with_its_looks_and_text() {
        let xml = r#"<xdr:sp macro="" textlink="Sheet1!$A$1"><xdr:nvSpPr><xdr:cNvPr id="2" name="Box &amp; co" hidden="1"/><xdr:cNvSpPr/></xdr:nvSpPr>
<xdr:spPr><a:xfrm rot="2700000" flipH="1"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 5000"/></a:avLst></a:prstGeom>
<a:gradFill rotWithShape="0"><a:gsLst><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs><a:gs pos="0"><a:schemeClr val="accent2"><a:lumMod val="75000"/><a:alpha val="50%"/></a:schemeClr></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>
<a:ln w="38100" cap="rnd" cmpd="tri"><a:solidFill><a:prstClr val="dkBlue"/></a:solidFill><a:prstDash val="dash"/><a:bevel/><a:tailEnd type="stealth" w="lg" len="sm"/></a:ln></xdr:spPr>
<xdr:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="major"><a:schemeClr val="lt1"/></a:fontRef></xdr:style>
<xdr:txBody><a:bodyPr lIns="0" anchor="ctr" vert="vert270" wrap="none"><a:normAutofit fontScale="62500" lnSpcReduction="20000"/></a:bodyPr><a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="1400" b="1"/></a:lvl1pPr></a:lstStyle>
<a:p><a:pPr marL="100" indent="-100"><a:spcBef><a:spcPts val="600"/></a:spcBef><a:buAutoNum type="romanLcPeriod" startAt="3"/></a:pPr><a:r><a:rPr b="0" u="sng"/><a:t>a &lt; b</a:t></a:r><a:br/><a:fld type="TxLink"><a:rPr baseline="30000"/><a:t>c</a:t></a:fld></a:p></xdr:txBody></xdr:sp>"#;
        let object = read(xml, &mut |_| None).unwrap();
        assert_eq!((object.name.as_str(), object.hidden), ("Box & co", true));
        assert_eq!((object.place.turn, object.place.flip_h), (45., true));
        assert_eq!((object.place.x, object.place.h), (10., 40.));
        let shape = read_shape(xml);
        assert_eq!(shape.link.as_deref(), Some("Sheet1!$A$1"));
        assert_eq!(
            shape.geometry,
            Geometry::Preset {
                name: "roundRect".into(),
                adjusts: vec![("adj".into(), 5000.)],
            }
        );
        let Some(Fill::Gradient(gradient)) = &shape.fill else {
            panic!("{:?}", shape.fill)
        };
        assert!(!gradient.turns);
        assert_eq!(gradient.way, GradientWay::Circle([0.5; 4]));
        assert_eq!(gradient.stops[0].0, 0., "in order");
        assert_eq!(gradient.stops[0].1.base, ColorBase::Theme(5));
        assert_eq!(
            gradient.stops[0].1.changes,
            [ColorChange::LumMod(0.75), ColorChange::Alpha(0.5)]
        );
        let line = &shape.line;
        assert_eq!((line.width, line.cap), (Some(38_100.), Some(Cap::Round)));
        assert_eq!(line.fill, Some(Fill::Solid(ShapeColor::rgb(0x00008B))));
        assert_eq!(line.join, Some(Join::Bevel));
        assert_eq!(line.compound, Some(Compound::Triple));
        assert_eq!(line.start, None);
        assert_eq!(
            line.end,
            Some(Head {
                kind: HeadKind::Stealth,
                width: 2,
                length: 0
            })
        );
        let style = shape.style.unwrap();
        assert_eq!((style.line.0, style.fill.0, style.heading), (2, 1, true));
        let body = shape.text.unwrap();
        assert_eq!(body.insets, [0, 45_720, 91_440, 45_720]);
        assert_eq!((body.anchor, body.way), (TextAnchor::Middle, TextWay::Up));
        assert_eq!((body.wrap, body.font_scale), (false, 0.625));
        assert!((body.line_scale - 0.8).abs() < 1e-9);
        let p = &body.paragraphs[0];
        assert_eq!((p.align, p.first), (TextAlign::Center, -100));
        assert_eq!(p.before, Spacing::Points(6.));
        assert_eq!(p.bullet, Some(Bullet::Number("romanLcPeriod".into(), 3)));
        assert_eq!(body.plain(), "a < b\nc");
        let looks: Vec<_> = p.runs.iter().map(|r| (r.look.size, r.look.bold)).collect();
        assert_eq!(looks, [(14., false), (14., true), (14., true)]);
        assert_eq!(p.runs[2].look.raised, 0.3);
    }

    #[test]
    fn a_group_is_read_with_what_is_in_it() {
        let picture = Arc::new(Picture {
            format: zcel_core::PictureFormat::Png,
            bytes: Arc::from(&b"x"[..]),
        });
        let xml = r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="4" name="Group 3"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/><a:chOff x="5" y="6"/><a:chExt cx="7" cy="8"/></a:xfrm></xdr:grpSpPr>
<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="5" name="A"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:custGeom><a:avLst/><a:gdLst><a:gd name="x1" fmla="*/ 1 w 2"/></a:gdLst><a:pathLst><a:path w="10" h="10" fill="none"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="x1" y="5"/></a:lnTo><a:cubicBezTo><a:pt x="1" y="1"/><a:pt x="2" y="2"/><a:pt x="3" y="3"/></a:cubicBezTo><a:close/></a:path></a:pathLst></a:custGeom></xdr:spPr></xdr:sp>
<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="6" name="B"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId7"/><a:srcRect l="10000"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr/></xdr:pic>
<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="7" name="C"/></xdr:nvGraphicFramePr></xdr:graphicFrame></xdr:grpSp>"#;
        let mut asked = Vec::new();
        let group = read(xml, &mut |rid| {
            asked.push(rid.to_owned());
            Some(picture.clone())
        })
        .unwrap();
        assert_eq!(asked, ["rId7"]);
        let ObjectKind::Group { space, members, .. } = &group.kind else {
            panic!("{group:?}")
        };
        assert_eq!(*space, [5., 6., 7., 8.]);
        assert_eq!(members.len(), 3);
        let ObjectKind::Shape(custom) = &members[0].kind else {
            panic!()
        };
        let Geometry::Custom(custom) = &custom.geometry else {
            panic!()
        };
        assert_eq!(custom.paths[0].fill, PathFill::None);
        assert_eq!(custom.paths[0].commands.len(), 4);
        assert_eq!(custom.guides[0].args, ["1", "w", "2"]);
        assert!(matches!(&members[1].kind, ObjectKind::Shape(s)
            if matches!(&s.fill, Some(Fill::Picture(p)) if p.crop == [0.1, 0., 0., 0.])));
        assert!(matches!(&members[2].kind, ObjectKind::Unknown(_)));
    }

    #[test]
    fn the_theme_gives_its_fonts_lines_and_fills() {
        let theme = theme(include_str!("office-2013-theme.xml")).unwrap();
        assert_eq!(theme.minor, "Calibri");
        assert_eq!((theme.fills.len(), theme.lines.len()), (3, 3));
        assert!(matches!(theme.fills[0], Fill::Solid(_)));
        assert!(matches!(theme.fills[1], Fill::Gradient(_)));
        assert_eq!(theme.backgrounds.len(), 3);
        assert!(theme.lines[0].width.is_some());
    }

    #[test]
    fn colours_go_by_the_webs_names_too() {
        assert!(NAMED.is_sorted_by(|a, b| a.0 < b.0));
        assert_eq!(named("ltGray"), Some(0xD3D3D3));
        assert_eq!(named("medSeaGreen"), Some(0x3CB371));
        assert_eq!(named("lightGrey"), Some(0xD3D3D3));
        assert_eq!(named("nonesuch"), None);
    }
}
