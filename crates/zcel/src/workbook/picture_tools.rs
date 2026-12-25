//! The commands of the Picture Format tab: the galleries of what a picture
//! can be made to look like, each shown on the picture itself, cropping by
//! hand, Compress Pictures and Change Picture. The galleries of effects are
//! Shape Format's too, shown on the shape, and those of WordArt and of
//! Text Effects are here, shown on a letter. What they do to a picture is
//! in `state/pictures.rs`.

use std::collections::VecDeque;
use std::sync::Arc;

use gpui::{
    Action, AnyElement, Bounds, Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent,
    PathPromptOptions, Pixels, Point, RenderImage, ScrollHandle, SharedString, Stateful, Window,
    actions, canvas, div, point, prelude::*, px, size,
};
use zcel_core::shape::adjust::{PictureEffect, changed};
use zcel_core::shape::effect::{Effects, Tone};
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::mark::{Mark, Segment};
use zcel_core::shape::text::{TextAlign, TextAnchor};
use zcel_core::shape::{Fill, LineLook, Object, ObjectKind, Place};
use zcel_core::theme::ThemeEffects;
use zcel_core::{Anchor, Drawing, DrawingId, DrawingKind, Marker, Picture, SheetId};
use zcel_io::shapes::{self, BodyEdit, EffectKind, LetterEdit, Look, NewShape, Recolor, ShapeEdit};
use zcel_io::{FontBook, raster};

use super::document::Notice;
use super::shape_tools::{ChangeShapeGallery, line_menus, placed, turned_cursor};
use super::{Cancel, Drag, Workbook, colors, dialog, widgets};
use crate::state::format_object::{Value, What, format_effects};
use crate::state::pictures::{Compression, Crop, CropGrab, CropTo, MadePictures};
use crate::state::{Handle, Rect};

actions!(
    zcel,
    [
        /// Open the galleries of what a picture can look like.
        PictureStylesGallery,
        PictureCorrections,
        PictureColors,
        PictureTransparency,
        PictureArtisticEffects,
        PictureShadows,
        PictureReflections,
        PictureGlows,
        PictureSoftEdges,
        /// Open the galleries of what letters can look like.
        InsertWordArt,
        WordArtStylesGallery,
        TextShadows,
        TextReflections,
        TextGlows,
        TextTransforms,
        /// The next press on the picture says which colour is clear.
        SetTransparentColor,
        CompressPictures,
        ResetPicture,
        ResetPictureAndSize,
        ChangePictureFromFile,
        ChangePictureFromClipboard,
        CropPicture,
        CropFill,
        CropFit
    ]
);

/// Crops the selected pictures to so many times as wide as high.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct CropRatio {
    pub across: u32,
    pub down: u32,
}

const DIALOG_CONTEXT: &str = "StyleDialog";
/// The room for a picture in a gallery cell, and the picture in it.
const CELL: (f32, f32) = (76., 60.);
const SAMPLE: (f32, f32) = (52., 38.);
/// How wide the picture a gallery shows is taken to be, in pixels: the
/// frames and the shadows are as large beside it as on a picture so wide.
const SAMPLE_WIDTH: f32 = 176.;
/// What a gallery cell takes beside its content.
const CELL_EXTRA: f32 = 4. + 2.;
/// What the letters a gallery shows are on, and how much smaller than at
/// 100% they are.
const LETTERS: (f32, f32) = (68., 52.);
const LETTERS_SCALE: f32 = 0.5;
const LIST_H: f32 = 460.;
/// The black marks that crop: how long and how thick they are, and how far
/// about them a press takes hold.
const CROP_MARK: f32 = 14.;
const CROP_THICK: f32 = 3.;
const CROP_REACH: f32 = 16.;
/// The handles at the corners of the whole image.
const WHOLE_HANDLE: f32 = 9.;

/// The proportions of Crop > Aspect Ratio.
const RATIOS: [(&str, &[(u32, u32)]); 3] = [
    ("Square", &[(1, 1)]),
    ("Portrait", &[(2, 3), (3, 4), (3, 5), (4, 5)]),
    (
        "Landscape",
        &[(3, 2), (4, 3), (5, 3), (5, 4), (16, 9), (16, 10)],
    ),
];
/// The resolutions of Compress Pictures, in pixels to an inch.
const RESOLUTIONS: [(&str, Option<f32>); 5] = [
    ("&HD (330 ppi): for high-definition displays", Some(330.)),
    (
        "&Print (220 ppi): for most printers and screens",
        Some(220.),
    ),
    ("&Web (150 ppi): for web pages and projectors", Some(150.)),
    ("&E-mail (96 ppi): for sharing", Some(96.)),
    ("&Use the pixels there are", None),
];

/// The galleries of this tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gallery {
    Styles,
    Corrections,
    Color,
    Transparency,
    Artistic,
    Shadow,
    Reflection,
    Glow,
    SoftEdges,
    /// The styles of new WordArt, and those for the text there is.
    NewWordArt,
    WordArt,
    TextShadow,
    TextReflection,
    TextGlow,
    Transform,
}

/// Something a gallery offers: its name and what it does to a picture.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Choice {
    pub name: SharedString,
    pub edits: Vec<ShapeEdit>,
    /// What it makes of a picture's image instead.
    pub effects: Vec<PictureEffect>,
}

impl Choice {
    fn new(name: impl Into<SharedString>, edit: ShapeEdit) -> Self {
        Self {
            name: name.into(),
            edits: vec![edit],
            effects: Vec::new(),
        }
    }

    fn effect(name: impl Into<SharedString>, effect: PictureEffect) -> Self {
        Self {
            name: name.into(),
            edits: Vec::new(),
            effects: vec![effect],
        }
    }
}

type Groups = Vec<(&'static str, Vec<Choice>)>;

impl Gallery {
    fn title(self) -> &'static str {
        match self {
            Self::Styles => "Picture Styles",
            Self::Corrections => "Corrections",
            Self::Color => "Color",
            Self::Transparency => "Transparency",
            Self::Artistic => "Artistic Effects",
            Self::Shadow => "Shadow",
            Self::Reflection => "Reflection",
            Self::Glow => "Glow",
            Self::SoftEdges => "Soft Edges",
            Self::NewWordArt => "WordArt",
            Self::WordArt => "WordArt Styles",
            Self::TextShadow => "Text Shadow",
            Self::TextReflection => "Text Reflection",
            Self::TextGlow => "Text Glow",
            Self::Transform => "Transform",
        }
    }

    /// Whether it is for letters, which its samples then show.
    fn is_of_text(self) -> bool {
        matches!(
            self,
            Self::NewWordArt
                | Self::WordArt
                | Self::TextShadow
                | Self::TextReflection
                | Self::TextGlow
                | Self::Transform
        )
    }

    /// Whether it is for shapes as well as for pictures.
    fn is_effect(self) -> bool {
        matches!(
            self,
            Self::Shadow | Self::Reflection | Self::Glow | Self::SoftEdges
        )
    }

    fn columns(self) -> usize {
        match self {
            Self::Styles | Self::Color | Self::Transparency => 7,
            Self::Corrections | Self::Artistic | Self::NewWordArt => 5,
            Self::Glow | Self::TextGlow => 6,
            Self::Transform => 4,
            Self::Shadow
            | Self::Reflection
            | Self::SoftEdges
            | Self::WordArt
            | Self::TextShadow
            | Self::TextReflection => 3,
        }
    }

    /// What it offers, by group, with Excel's names.
    pub(super) fn groups(self) -> Groups {
        let looks = |looks: &[Look]| -> Vec<Choice> {
            looks
                .iter()
                .map(|look| Choice::new(look.name, ShapeEdit::Look(*look)))
                .collect()
        };
        let none = |name, kind| vec![Choice::new(name, ShapeEdit::NoEffect(kind))];
        let of_text = |looks: &[Look]| -> Vec<Choice> {
            let edit = |look: &Look| ShapeEdit::Letters(LetterEdit::Look(*look));
            let choice = |look: &Look| Choice::new(look.name, edit(look));
            looks.iter().map(choice).collect()
        };
        let no_text = |name, kind| {
            let edit = ShapeEdit::Letters(LetterEdit::NoEffect(kind));
            vec![Choice::new(name, edit)]
        };
        let styles = || -> Vec<Choice> {
            let choice = |look: &Look| Choice::new(look.name, ShapeEdit::WordArt(Some(*look)));
            shapes::wordart_styles().iter().map(choice).collect()
        };
        match self {
            Self::Styles => vec![("Picture Styles", looks(shapes::picture_styles()))],
            Self::Corrections => {
                let steps = [-40, -20, 0, 20, 40];
                let all = steps.iter().flat_map(|contrast| {
                    steps.map(|bright| {
                        let named = |v: i32| format!("{}{v}%", if v > 0 { "+" } else { "" });
                        Choice::effect(
                            format!(
                                "Brightness: {} Contrast: {}",
                                named(bright),
                                named(*contrast)
                            ),
                            PictureEffect::Light {
                                bright: f64::from(bright) / 100.,
                                contrast: f64::from(*contrast) / 100.,
                            },
                        )
                    })
                });
                let sharp = [
                    ("Soften: 50%", -0.5),
                    ("Soften: 25%", -0.25),
                    ("Sharpen: 0%", 0.),
                    ("Sharpen: 25%", 0.25),
                    ("Sharpen: 50%", 0.5),
                ];
                let sharp = sharp.map(|(n, by)| Choice::effect(n, PictureEffect::Sharpen(by)));
                vec![
                    ("Sharpen/Soften", sharp.into()),
                    ("Brightness/Contrast", all.collect()),
                ]
            }
            Self::Color => {
                let one =
                    |name: &'static str, recolor| Choice::new(name, ShapeEdit::Recolor(recolor));
                let plain = vec![
                    one("No Recolor", Recolor::None),
                    one("Grayscale", Recolor::Grayscale),
                    one("Sepia", Recolor::Sepia),
                    one("Washout", Recolor::Washout),
                    one("Black and White: 25%", Recolor::BlackAndWhite(0.25)),
                    one("Black and White: 50%", Recolor::BlackAndWhite(0.5)),
                    one("Black and White: 75%", Recolor::BlackAndWhite(0.75)),
                ];
                let row = |first: u8, end: &str, recolor: fn(u8) -> Recolor| -> Vec<Choice> {
                    let ground = match first {
                        2 => "Background color 2",
                        _ => "Text color 2",
                    };
                    let named = std::iter::once((ground.to_owned(), first))
                        .chain((1..=6).map(|n| (format!("Accent color {n}"), 3 + n)));
                    named
                        .map(|(name, theme)| {
                            let edit = ShapeEdit::Recolor(recolor(theme));
                            Choice::new(format!("{name} {end}"), edit)
                        })
                        .collect()
                };
                let strong = [0, 33, 66, 100, 200, 300, 400].map(|v| {
                    let effect = PictureEffect::Saturation(f64::from(v) / 100.);
                    Choice::effect(format!("Saturation: {v}%"), effect)
                });
                let warm = [4700, 5300, 5900, 6500, 7200, 8800, 11200].map(|v| {
                    let effect = PictureEffect::Temperature(f64::from(v));
                    Choice::effect(format!("Temperature: {v} K"), effect)
                });
                vec![
                    ("Color Saturation", strong.into()),
                    ("Color Tone", warm.into()),
                    ("Recolor", plain),
                    ("Dark Variations", row(3, "Dark", Recolor::Dark)),
                    ("Light Variations", row(2, "Light", Recolor::Light)),
                ]
            }
            Self::Transparency => {
                let all = [0, 15, 30, 50, 65, 80, 95].map(|share| {
                    let edit = ShapeEdit::Transparency(f64::from(share) / 100.);
                    Choice::new(format!("Transparency: {share}%"), edit)
                });
                vec![("Transparency", all.into())]
            }
            Self::Artistic => {
                let none = PictureEffect::Artistic {
                    name: String::new(),
                    values: Vec::new(),
                };
                let all = vec![
                    Choice::effect("None", none),
                    Choice::effect("Blur", PictureEffect::blur()),
                ];
                vec![("Artistic Effects", all)]
            }
            Self::Shadow => {
                let mut out = vec![("No Shadow", none("No Shadow", EffectKind::Shadow))];
                out.extend(shapes::shadows().map(|(name, all)| (name, looks(all))));
                out
            }
            Self::Reflection => vec![
                (
                    "No Reflection",
                    none("No Reflection", EffectKind::Reflection),
                ),
                ("Reflection Variations", looks(shapes::reflections())),
            ],
            Self::Glow => vec![
                ("No Glow", none("No Glow", EffectKind::Glow)),
                ("Glow Variations", looks(shapes::glows())),
            ],
            Self::SoftEdges => vec![
                (
                    "No Soft Edges",
                    none("No Soft Edges", EffectKind::SoftEdges),
                ),
                ("Soft Edge Variations", looks(shapes::soft_edges())),
            ],
            Self::NewWordArt => vec![("WordArt", styles())],
            Self::WordArt => vec![
                ("WordArt Styles", styles()),
                (
                    "No Style",
                    vec![Choice::new("Clear WordArt", ShapeEdit::WordArt(None))],
                ),
            ],
            Self::TextShadow => {
                let mut out = vec![("No Shadow", no_text("No Shadow", EffectKind::Shadow))];
                out.extend(shapes::text_shadows().map(|(name, all)| (name, of_text(all))));
                out
            }
            Self::TextReflection => vec![
                (
                    "No Reflection",
                    no_text("No Reflection", EffectKind::Reflection),
                ),
                ("Reflection Variations", of_text(shapes::text_reflections())),
            ],
            Self::TextGlow => vec![
                ("No Glow", no_text("No Glow", EffectKind::Glow)),
                ("Glow Variations", of_text(shapes::glows())),
            ],
            Self::Transform => {
                let edit = |warp| ShapeEdit::Body(BodyEdit::Warp(warp));
                let mut out = vec![("No Transform", vec![Choice::new("None", edit(None))])];
                out.extend(shapes::TRANSFORMS.iter().map(|(group, all)| {
                    let choice =
                        |(name, warp): &shapes::Transform| Choice::new(*name, edit(Some(*warp)));
                    (*group, all.iter().map(choice).collect())
                }));
                out
            }
        }
    }
}

/// A choice drawn on the picture, with where it goes from the corner of the
/// picture in its cell. `None` where nothing shows.
type Sample = Option<(Arc<RenderImage>, [f32; 4])>;

/// The samples of a gallery.
struct Samples {
    gallery: Gallery,
    /// The picture they are of.
    of: Arc<Object>,
    choices: Vec<(Choice, bool)>,
    /// Empty until they are drawn.
    images: Vec<Sample>,
    /// The picture in a cell.
    side: (f32, f32),
}

enum Popup {
    Gallery(Gallery),
    Compress(Compression),
}

/// What of the pictures' commands is going on in a window.
pub(super) struct PictureTools {
    popup: Option<Popup>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// Those of the ribbon's own gallery of styles, and of the one open.
    styles: Option<Samples>,
    open: Option<Samples>,
    pub(super) crop: Option<Crop>,
    /// The crop as it was when a drag took hold of it, and where.
    held: Option<(Crop, Point<Pixels>)>,
    /// The whole image of the picture cropped, with what it was drawn for:
    /// its size at 100% and the pixels to one of those.
    whole: Option<(WholeOf, Arc<RenderImage>, [f64; 4])>,
    drawing_whole: bool,
    /// A press on the picture says which colour is clear.
    clears: bool,
    /// What is still to be made of pictures' images, in turn, while the
    /// first of it is made on another thread.
    waiting: VecDeque<PictureOrder>,
    making: bool,
}

/// A change to pictures' images, as it was asked for.
struct PictureOrder {
    sheet: SheetId,
    ids: Vec<DrawingId>,
    /// The file the book was read from.
    package: Option<Arc<Vec<u8>>>,
    what: PictureChange,
}

pub(super) enum PictureChange {
    Effects(Vec<PictureEffect>),
    /// What a control of the Format Picture pane was set to.
    Format(What, Value),
    /// Reset Picture, with `true` its size too.
    Reset(bool),
}

/// Images of so many dots in all are made anew at once; more of them on
/// another thread, the pictures shown as they were until it is done.
const DOTS_AT_ONCE: u64 = 600_000;

type WholeOf = (f32, f32, f32);

impl PictureTools {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            popup: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            styles: None,
            open: None,
            crop: None,
            held: None,
            whole: None,
            drawing_whole: false,
            clears: false,
            waiting: VecDeque::new(),
            making: false,
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.popup.is_some()
    }

    /// Whether the next press on the sheet chooses a colour.
    pub(super) fn waits(&self) -> bool {
        self.clears
    }
}

/// The menu of Picture Effects, and of Shape Effects.
pub fn effects_menu() -> Vec<MenuItem> {
    use super::ribbon_actions::missing_item;
    vec![
        missing_item("Preset"),
        MenuItem::action("Shadow\u{2026}", PictureShadows),
        MenuItem::action("Reflection\u{2026}", PictureReflections),
        MenuItem::action("Glow\u{2026}", PictureGlows),
        MenuItem::action("Soft Edges\u{2026}", PictureSoftEdges),
        missing_item("Bevel"),
        missing_item("3-D Rotation"),
    ]
}

/// The menu of Text Effects.
pub fn text_effects_menu() -> Vec<MenuItem> {
    use super::ribbon_actions::missing_item;
    vec![
        MenuItem::action("Shadow\u{2026}", TextShadows),
        MenuItem::action("Reflection\u{2026}", TextReflections),
        MenuItem::action("Glow\u{2026}", TextGlows),
        missing_item("Bevel"),
        missing_item("3-D Rotation"),
        MenuItem::action("Transform\u{2026}", TextTransforms),
    ]
}

/// The menu of Picture Border: its palette, then what the line is.
pub fn border_menu() -> Vec<MenuItem> {
    let mut items = line_menus();
    items.insert(3, super::ribbon_actions::missing_item("Sketched"));
    items
}

/// The menu of Change Picture.
pub fn change_menu() -> Vec<MenuItem> {
    use super::ribbon_actions::missing_item;
    vec![
        MenuItem::action("This Device\u{2026}", ChangePictureFromFile),
        missing_item("From Stock Images\u{2026}"),
        missing_item("From Online Sources\u{2026}"),
        missing_item("From Icons\u{2026}"),
        MenuItem::action("From Clipboard", ChangePictureFromClipboard),
    ]
}

/// The menu of Reset Picture.
pub fn reset_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Reset Picture", ResetPicture),
        MenuItem::action("Reset Picture & Size", ResetPictureAndSize),
    ]
}

/// The menu of Crop.
pub fn crop_menu() -> Vec<MenuItem> {
    let mut ratios = Vec::new();
    for (n, (_, all)) in RATIOS.iter().enumerate() {
        if n > 0 {
            ratios.push(MenuItem::separator());
        }
        ratios.extend(all.iter().map(|(across, down)| {
            let to = CropRatio {
                across: *across,
                down: *down,
            };
            MenuItem::action(format!("{across}:{down}"), to)
        }));
    }
    vec![
        MenuItem::action("Crop", CropPicture),
        MenuItem::action("Crop to Shape\u{2026}", ChangeShapeGallery),
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: "Aspect Ratio".into(),
            items: ratios,
        }),
        MenuItem::separator(),
        MenuItem::action("Fill", CropFill),
        MenuItem::action("Fit", CropFit),
    ]
}

/// The galleries that stand in for the lists of the ribbon's controls.
pub(super) fn gallery_of(control: &str) -> Option<Box<dyn Action>> {
    match control {
        "picture_format.adjust.corrections" => Some(Box::new(PictureCorrections)),
        "picture_format.adjust.color" => Some(Box::new(PictureColors)),
        "picture_format.adjust.artistic_effects" => Some(Box::new(PictureArtisticEffects)),
        "picture_format.adjust.transparency" => Some(Box::new(PictureTransparency)),
        "insert.text.wordart" => Some(Box::new(InsertWordArt)),
        _ => None,
    }
}

/// `drawing` as a gallery shows it, `w` by `h` pixels large and upright,
/// with `edits` made and `image` in the place of its own; a shape's text,
/// which would not be read at that size, left out.
fn sample_of(
    drawing: &Drawing,
    edits: &[ShapeEdit],
    effects: &ThemeEffects,
    image: Option<&Arc<Picture>>,
    (w, h): (f32, f32),
) -> Option<Drawing> {
    let mut new = shapes::edited_in(drawing, edits, effects)?;
    let object = new.kind.object_mut()?;
    object.place = Place {
        w: f64::from(w) * 9525.,
        h: f64::from(h) * 9525.,
        ..Place::default()
    };
    object.hidden = false;
    if let ObjectKind::Shape(shape) = &mut object.kind {
        shape.text = None;
        if let (Some(Fill::Picture(fill)), Some(image)) = (&mut shape.fill, image) {
            fill.picture = Arc::clone(image);
        }
    }
    Some(new)
}

/// Letters `w` by `h` pixels large with `edits` made to them, for a
/// gallery to show: an A, or a word for a transform to bend.
fn letters_of(gallery: Gallery, edits: &[ShapeEdit], (w, h): (f32, f32)) -> Option<Drawing> {
    let (text, size) = match gallery {
        Gallery::Transform => ("abcde", 24.),
        _ => ("A", 48.),
    };
    let side = [w, h].map(|v| (v * 9525.) as i64);
    let new = shapes::new_shape(&NewShape {
        preset: "rect",
        name: String::new(),
        text_box: true,
        heads: (false, false),
        flips: (false, false),
        anchor: Anchor::OneCell {
            from: Marker::default(),
            size: (side[0], side[1]),
        },
        at: [0, 0, side[0], side[1]],
    });
    let mut all = vec![
        ShapeEdit::Fill(None),
        ShapeEdit::Line(None),
        ShapeEdit::Text(text.to_owned()),
        ShapeEdit::Letters(LetterEdit::Size(size)),
        ShapeEdit::Align(TextAlign::Center),
        ShapeEdit::Anchor(TextAnchor::Middle),
    ];
    all.extend_from_slice(edits);
    shapes::edited(&new, &all)
}

/// The whole image of `crop`'s picture, with nothing around it.
fn whole_of(crop: &Crop, drawing: &Drawing) -> Drawing {
    let mut new = drawing.clone();
    if let Some(object) = new.kind.object_mut() {
        object.place.w = f64::from(crop.whole.w) * 9525.;
        object.place.h = f64::from(crop.whole.h) * 9525.;
        if let ObjectKind::Shape(shape) = &mut object.kind {
            shape.geometry = Geometry::preset("rect");
            shape.line = LineLook::default();
            shape.style = None;
            shape.effects = Effects::default();
            shape.behind = None;
            if let Some(Fill::Picture(fill)) = &mut shape.fill {
                fill.crop = [0.; 4];
            }
        }
    }
    new
}

/// `rect` turned a quarter about its middle when `place` is on its side.
fn box_of(rect: Rect, place: &Place) -> (f32, f32) {
    match place.is_sideways() {
        true => (rect.h, rect.w),
        false => (rect.w, rect.h),
    }
}

/// Handles actions with a function of the workbook each.
macro_rules! on {
    ($root:expr, $cx:expr, { $($action:ty => $f:expr),* $(,)? }) => {
        $root$(.on_action($cx.listener(|this, action: &$action, window, cx| {
            let f: fn(&mut Self, &$action, &mut Window, &mut Context<Self>) = $f;
            f(this, action, window, cx);
        })))*
    };
}

impl Workbook {
    pub(super) fn picture_actions(root: Div, cx: &mut Context<Self>) -> Div {
        on!(root, cx, {
            PictureStylesGallery => |t, _, w, cx| t.open_gallery(Gallery::Styles, w, cx),
            PictureCorrections => |t, _, w, cx| t.open_gallery(Gallery::Corrections, w, cx),
            PictureColors => |t, _, w, cx| t.open_gallery(Gallery::Color, w, cx),
            PictureTransparency => |t, _, w, cx| t.open_gallery(Gallery::Transparency, w, cx),
            PictureArtisticEffects => |t, _, w, cx| t.open_gallery(Gallery::Artistic, w, cx),
            PictureShadows => |t, _, w, cx| t.open_gallery(Gallery::Shadow, w, cx),
            PictureReflections => |t, _, w, cx| t.open_gallery(Gallery::Reflection, w, cx),
            PictureGlows => |t, _, w, cx| t.open_gallery(Gallery::Glow, w, cx),
            PictureSoftEdges => |t, _, w, cx| t.open_gallery(Gallery::SoftEdges, w, cx),
            InsertWordArt => |t, _, w, cx| t.open_gallery(Gallery::NewWordArt, w, cx),
            WordArtStylesGallery => |t, _, w, cx| t.open_gallery(Gallery::WordArt, w, cx),
            TextShadows => |t, _, w, cx| t.open_gallery(Gallery::TextShadow, w, cx),
            TextReflections => |t, _, w, cx| t.open_gallery(Gallery::TextReflection, w, cx),
            TextGlows => |t, _, w, cx| t.open_gallery(Gallery::TextGlow, w, cx),
            TextTransforms => |t, _, w, cx| t.open_gallery(Gallery::Transform, w, cx),
            SetTransparentColor => |t, _, w, cx| t.wait_for_color(w, cx),
            CompressPictures => |t, _, w, cx| {
                t.finish_crop(cx);
                let how = Compression { selected: true, cut: true, per_inch: None };
                t.open_picture_popup(Popup::Compress(how), w, cx);
            },
            ResetPicture => |t, _, _, cx| t.change_images(PictureChange::Reset(false), cx),
            ResetPictureAndSize => |t, _, _, cx| t.change_images(PictureChange::Reset(true), cx),
            ChangePictureFromFile => |t, _, w, cx| t.choose_other_picture(w, cx),
            ChangePictureFromClipboard => |t, _, _, cx| t.paste_other_picture(cx),
            CropPicture => |t, _, w, cx| t.toggle_crop(w, cx),
            CropFill => |t, _, _, cx| t.update(cx, |s| { s.crop_pictures(CropTo::Fill); }),
            CropFit => |t, _, _, cx| t.update(cx, |s| { s.crop_pictures(CropTo::Fit); }),
            CropRatio => |t, a, _, cx| {
                let to = CropTo::Ratio(a.across, a.down);
                t.update(cx, |s| { s.crop_pictures(to); });
            },
        })
    }

    /// Whether a picture is selected.
    pub(super) fn on_picture(&self) -> bool {
        let drawing = self.state.selected_drawing();
        drawing.is_some_and(|d| matches!(d.kind, DrawingKind::Picture(_)))
    }

    fn open_picture_popup(&mut self, popup: Popup, window: &mut Window, cx: &mut Context<Self>) {
        self.pictures.popup = None;
        self.pictures.open = None;
        let takes = match popup {
            Popup::Gallery(gallery) if gallery.is_effect() => {
                let drawing = self.state.selected_drawing();
                drawing.is_some_and(|d| d.kind.object().is_some())
            }
            Popup::Gallery(Gallery::NewWordArt) => {
                // Refused at once, and not once a style is chosen.
                let takes = !self.state.on_chart_sheet() && self.state.may_add_drawing();
                if !takes {
                    self.apply(cx, |_| {});
                }
                takes
            }
            Popup::Gallery(gallery) if gallery.is_of_text() => self.state.shape_has_text(),
            _ => self.on_picture(),
        };
        if self.is_modal() || !takes || !self.state.commit() {
            cx.notify();
            return;
        }
        self.pictures.popup = Some(popup);
        self.pictures.scroll = ScrollHandle::new();
        self.dialog_keys.enter_field();
        window.focus(&self.pictures.focus, cx);
        cx.notify();
    }

    fn open_gallery(&mut self, gallery: Gallery, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_crop(cx);
        self.open_picture_popup(Popup::Gallery(gallery), window, cx);
    }

    fn close_picture_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pictures.popup = None;
        self.pictures.open = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn pick_look(&mut self, choice: &Choice, window: &mut Window, cx: &mut Context<Self>) {
        let new = matches!(
            self.pictures.popup,
            Some(Popup::Gallery(Gallery::NewWordArt))
        );
        self.close_picture_popup(window, cx);
        if let (true, Some(ShapeEdit::WordArt(Some(style)))) = (new, choice.edits.first()) {
            let mut made = false;
            self.update(cx, |s| made = s.insert_wordart(style));
            if made {
                self.type_in_new_shape();
            }
            return;
        }
        if !choice.effects.is_empty() {
            let effects = PictureChange::Effects(choice.effects.clone());
            self.change_images(effects, cx);
            return;
        }
        self.update(cx, |s| {
            s.edit_shapes(&choice.edits);
        });
    }

    /// Changes what the images of the selected pictures are made with.
    pub(super) fn change_images(&mut self, what: PictureChange, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        self.finish_crop(cx);
        if !self.state.may_change_drawings() {
            self.apply(cx, |_| {});
            return;
        }
        let (sheet, ids) = (self.state.sheet(), self.state.selected_drawings());
        // A slider pulled on while an image is made leaves its last place
        // to be made, not each it went over.
        if let PictureChange::Format(what, _) = &what {
            let over = self.pictures.waiting.back().is_some_and(|last| {
                last.sheet == sheet
                    && last.ids == ids
                    && matches!(&last.what, PictureChange::Format(of, _) if of == what)
            });
            if over {
                self.pictures.waiting.pop_back();
            }
        }
        let package = self.package();
        self.pictures.waiting.push_back(PictureOrder {
            sheet,
            ids,
            package,
            what,
        });
        self.make_images(cx);
    }

    /// Makes what is waited for, one order after another: each is made of
    /// what the one before left.
    fn make_images(&mut self, cx: &mut Context<Self>) {
        while !self.pictures.making {
            let Some(order) = self.pictures.waiting.pop_front() else {
                return;
            };
            let package = order.package.as_ref().map(|p| p.as_slice());
            let work = match &order.what {
                PictureChange::Effects(effects) => {
                    self.state
                        .begin_effects((order.sheet, &order.ids), package, effects)
                }
                // Of what the pictures have by now.
                PictureChange::Format(what, value) => {
                    let first = order.ids.first();
                    let effects = first.and_then(|id| {
                        let drawing = self.state.book.drawing(order.sheet, *id)?;
                        format_effects(drawing.kind.object()?.picture()?, *what, value)
                    });
                    let effects = effects.unwrap_or_default();
                    self.state
                        .begin_effects((order.sheet, &order.ids), package, &effects)
                }
                // Where its box is on a sheet not shown is not known.
                PictureChange::Reset(_) if order.sheet != self.state.sheet() => continue,
                PictureChange::Reset(size) => self.state.begin_reset(&order.ids, package, *size),
            };
            if work.is_empty() {
                continue;
            }
            if work.dots() <= DOTS_AT_ONCE {
                self.show_made(work.make(), cx);
                continue;
            }
            self.pictures.making = true;
            let made = cx.background_executor().spawn(async move { work.make() });
            cx.spawn(async move |this, cx| {
                let made = made.await;
                let _ = this.update(cx, |wb, cx| {
                    wb.pictures.making = false;
                    wb.show_made(made, cx);
                    wb.make_images(cx);
                });
            })
            .detach();
        }
    }

    fn show_made(&mut self, made: MadePictures, cx: &mut Context<Self>) {
        let (failed, plainer) = (made.failed > 0, made.plainer);
        self.apply(cx, |s| {
            s.end_pictures(made);
        });
        if failed && self.notice.is_none() {
            let why = "The picture couldn\u{2019}t be changed. It may be too large.";
            self.say_error(why.to_owned(), cx);
        } else if plainer && self.notice.is_none() {
            self.notice = Some(Notice::info(
                "The picture shows without its artistic effect, which zcel can\u{2019}t draw. \
                 The effect stays in the file.",
            ));
            cx.notify();
        }
    }

    /// Asks for an image file to show in the place of the selected
    /// picture's.
    fn choose_other_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.on_picture() {
            return;
        }
        self.finish_crop(cx);
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Insert".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |wb, cx| {
                for path in paths.iter().take(1) {
                    match super::drawings::read_picture(path) {
                        Ok(picture) => wb.show_other_picture(picture, cx),
                        Err(why) => wb.say_error(why, cx),
                    }
                }
            });
        })
        .detach();
    }

    fn paste_other_picture(&mut self, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        let picture = item.iter().flat_map(|i| i.entries()).find_map(|e| match e {
            gpui::ClipboardEntry::Image(image) => super::clipboard::picture_of(image),
            _ => None,
        });
        match picture {
            Some(picture) => self.show_other_picture(picture, cx),
            None => self.say_error("There is no picture on the clipboard.".to_owned(), cx),
        }
    }

    fn say_error(&mut self, why: String, cx: &mut Context<Self>) {
        self.notice = Some(Notice::error(why));
        cx.notify();
    }

    fn show_other_picture(&mut self, picture: Picture, cx: &mut Context<Self>) {
        let package = self.package();
        let mut done = true;
        self.update(cx, |s| {
            done = s.change_picture(package.as_ref().map(|p| p.as_slice()), picture);
        });
        if !done && self.notice.is_none() {
            self.say_error("The picture couldn\u{2019}t be changed.".to_owned(), cx);
        }
    }

    fn compress(&mut self, how: Compression, window: &mut Window, cx: &mut Context<Self>) {
        let package = self.package();
        self.close_picture_popup(window, cx);
        let mut saved = None;
        self.update(cx, |s| {
            saved = s.compress_pictures(package.as_ref().map(|p| p.as_slice()), how);
        });
        if self.notice.is_none() {
            self.notice = Some(Notice::info(match saved {
                Some(bytes) => format!("The pictures take {} KB less.", bytes / 1024),
                None => "The pictures are as small as this makes them.".to_owned(),
            }));
        }
        cx.notify();
    }

    fn wait_for_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_crop(cx);
        self.close_picture_popup(window, cx);
        if !self.on_picture() || !self.state.may_change_drawings() {
            self.apply(cx, |_| {});
            return;
        }
        self.pictures.clears = true;
        self.notice = Some(Notice::info(
            "Press the colour in the picture to show what is behind it. Escape cancels.",
        ));
        cx.notify();
    }

    /// A press while a colour to make clear is waited for. Says whether one
    /// was.
    pub(super) fn press_clear_color(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !std::mem::take(&mut self.pictures.clears) {
            return false;
        }
        self.notice = None;
        let at = self.on_sheet(position);
        if let Some(id) = self.state.selected_drawing().map(|d| d.id) {
            self.update(cx, |s| {
                s.clear_color_at(id, at);
            });
        }
        cx.notify();
        true
    }

    fn toggle_crop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finish_crop(cx) {
            return;
        }
        if self.is_modal() || !self.state.commit() {
            return;
        }
        if !self.state.may_change_drawings() {
            self.apply(cx, |_| {});
            return;
        }
        self.pictures.crop = self.state.begin_crop();
        if self.pictures.crop.is_none() {
            self.say_error("Select one picture to crop it.".to_owned(), cx);
            return;
        }
        self.notice = Some(Notice::info(
            "Drag the black handles to crop, or the picture to move it under them. Arrow keys \
             move the picture, with Shift the right and the bottom side. Enter or Escape ends it.",
        ));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Ends cropping by hand, what was cropped one step to undo. Says
    /// whether a picture was being cropped.
    pub(super) fn finish_crop(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(crop) = self.pictures.crop.take() else {
            return false;
        };
        self.pictures.held = None;
        self.notice = None;
        self.apply(cx, |s| {
            s.end_crop(&crop);
        });
        true
    }

    /// Enter or Escape while a picture is cropped or a colour waited for.
    /// Says whether one was.
    pub(super) fn picture_key(&mut self, cx: &mut Context<Self>) -> bool {
        if std::mem::take(&mut self.pictures.clears) {
            self.notice = None;
            cx.notify();
            return true;
        }
        self.finish_crop(cx)
    }

    /// An arrow key while a picture is cropped: it moves the image, or with
    /// `side` the right or the bottom side of what stays. Says whether a
    /// picture is being cropped.
    pub(super) fn crop_by_key(
        &mut self,
        way: (f32, f32),
        side: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(crop) = &self.pictures.crop else {
            return false;
        };
        let place = crop.place();
        let new = if side {
            // Along the picture's own sides, however it is turned.
            let handle = Handle {
                dx: i8::from(way.0 != 0.),
                dy: i8::from(way.1 != 0.),
            };
            let along = placed(place, way);
            crop.pulled(CropGrab::Edge(handle), along, false)
        } else {
            crop.pulled(CropGrab::Image, way, false)
        };
        self.pictures.crop = Some(new);
        cx.notify();
        true
    }

    fn grab_crop(&mut self, grab: CropGrab, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(crop) = self.pictures.crop.clone() {
            self.pictures.held = Some((crop, event.position));
            self.drag = Drag::Crop(grab);
        }
        cx.notify();
    }

    /// Follows the pointer with what is dragged of a crop.
    pub(super) fn drag_crop(&mut self, grab: CropGrab, position: Point<Pixels>, keep: bool) {
        let Some((from, at)) = &self.pictures.held else {
            return;
        };
        let zoom = self.state.zoom();
        let delta = (
            f32::from(position.x - at.x) / zoom,
            f32::from(position.y - at.y) / zoom,
        );
        self.pictures.crop = Some(from.pulled(grab, delta, keep));
    }

    /// Ends cropping when its picture is not the one selected any more.
    pub(super) fn sync_crop(&mut self, cx: &mut Context<Self>) {
        let selected = self.state.selected_drawing().map(|d| d.id);
        if self
            .pictures
            .crop
            .as_ref()
            .is_some_and(|c| Some(c.id) != selected)
        {
            self.finish_crop(cx);
        }
        if self.pictures.clears && !self.on_picture() {
            self.pictures.clears = false;
        }
    }

    /// The picture being cropped, in the box it had, `rect`: its whole
    /// image, darkened where it is cropped off, and the handles.
    pub(super) fn crop_layer(
        &mut self,
        drawing: &Drawing,
        rect: Rect,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(crop) = self.pictures.crop.clone() else {
            return Vec::new();
        };
        let zoom = self.state.zoom();
        self.draw_whole(&crop, drawing, zoom * window.scale_factor(), window, cx);
        let place = *crop.place();
        // Where a place of the picture's own plane is in the box.
        let middle = (crop.was.x + crop.was.w / 2., crop.was.y + crop.was.h / 2.);
        let at = move |(x, y): (f32, f32)| {
            let (x, y) = placed(&place, (x - middle.0, y - middle.1));
            (x * zoom + rect.w / 2., y * zoom + rect.h / 2.)
        };
        let corners = |r: Rect| {
            let (right, bottom) = (r.x + r.w, r.y + r.h);
            [(r.x, r.y), (right, r.y), (right, bottom), (r.x, bottom)].map(at)
        };
        let (own, whole) = (corners(crop.own), corners(crop.whole));
        let holes = outline_of(drawing, crop.own, at);
        let image = self
            .pictures
            .whole
            .as_ref()
            .map(|((w, h, _), image, rect)| {
                // Stretched while the whole is pulled, until it is drawn anew.
                let now = box_of(crop.whole, &place);
                let was = box_of(
                    Rect {
                        w: *w,
                        h: *h,
                        ..Rect::default()
                    },
                    &place,
                );
                let (kx, ky) = (now.0 / was.0 * zoom, now.1 / was.1 * zoom);
                let center = at((
                    crop.whole.x + crop.whole.w / 2.,
                    crop.whole.y + crop.whole.h / 2.,
                ));
                let corner = (
                    center.0 - now.0 * zoom / 2. + rect[0] as f32 * kx,
                    center.1 - now.1 * zoom / 2. + rect[1] as f32 * ky,
                );
                (
                    Arc::clone(image),
                    corner,
                    (rect[2] as f32 * kx, rect[3] as f32 * ky),
                )
            });
        let paint = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let to = |(x, y): (f32, f32)| bounds.origin + point(px(x), px(y));
                if let Some((image, corner, (w, h))) = image {
                    let frame = Bounds::new(to(corner), size(px(w), px(h)));
                    let _ =
                        window.paint_image(frame, frame, gpui::Corners::default(), image, 0, false);
                }
                // What is cropped off is the whole image less the shape:
                // where the two lie over each other nothing is filled.
                let mut shade = gpui::PathBuilder::fill();
                shade.move_to(to(whole[0]));
                whole[1..].iter().for_each(|p| shade.line_to(to(*p)));
                shade.close();
                add_outline(&mut shade, &holes, &to);
                if let Ok(path) = shade.build() {
                    window.paint_path(path, colors::crop_shade());
                }
                let mut frame = gpui::PathBuilder::stroke(px(1.));
                for corners in [own, whole] {
                    frame.move_to(to(corners[0]));
                    corners[1..].iter().for_each(|p| frame.line_to(to(*p)));
                    frame.close();
                }
                if let Ok(path) = frame.build() {
                    window.paint_path(path, colors::grid_selection());
                }
                for (thick, color) in [
                    (CROP_THICK + 2., colors::cell_bg()),
                    (CROP_THICK, colors::crop_mark()),
                ] {
                    let mut marks = gpui::PathBuilder::stroke(px(thick));
                    for i in 0..4 {
                        crop_marks(&mut marks, own[(i + 3) % 4], own[i], own[(i + 1) % 4], &to);
                    }
                    if let Ok(path) = marks.build() {
                        window.paint_path(path, color);
                    }
                }
            },
        );
        let mut out = vec![paint.absolute().inset_0().into_any_element()];
        let area = |cx: &mut Context<Self>, (x, y): (f32, f32), (w, h): (f32, f32), grab| {
            div()
                .absolute()
                .left(px(x - w / 2.))
                .top(px(y - h / 2.))
                .w(px(w))
                .h(px(h))
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        this.grab_crop(grab, event, cx);
                    }),
                )
                .on_mouse_move(cx.listener(Self::on_mouse_move))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                        this.end_drag((event.modifiers.control, event.modifiers.alt), cx);
                    }),
                )
        };
        // The whole image, wherever it reaches, moves it.
        let reach = |all: [(f32, f32); 4]| {
            let span = |of: fn(&(f32, f32)) -> f32| {
                let low = all.iter().map(of).fold(f32::MAX, f32::min);
                (low, all.iter().map(of).fold(f32::MIN, f32::max))
            };
            let ((l, r), (t, b)) = (span(|p| p.0), span(|p| p.1));
            (((l + r) / 2., (t + b) / 2.), (r - l, b - t))
        };
        for (center, side) in [reach(whole), reach(own)] {
            let el = area(cx, center, side, CropGrab::Image);
            out.push(el.cursor(gpui::CursorStyle::OpenHand).into_any_element());
        }
        let of = |r: Rect, handle: Handle| {
            let share = |v: i8| (f32::from(v) + 1.) / 2.;
            at((r.x + r.w * share(handle.dx), r.y + r.h * share(handle.dy)))
        };
        let shown = |handle: Handle| Handle {
            dx: if place.flip_h { -handle.dx } else { handle.dx },
            dy: if place.flip_v { -handle.dy } else { handle.dy },
        };
        for handle in Handle::ALL {
            let cursor = turned_cursor(shown(handle), place.turn);
            if handle.dx != 0 && handle.dy != 0 {
                let side = (WHOLE_HANDLE, WHOLE_HANDLE);
                let el = area(cx, of(crop.whole, handle), side, CropGrab::Whole(handle))
                    .rounded_full()
                    .bg(colors::cell_bg())
                    .border_1()
                    .border_color(colors::grid_selection())
                    .cursor(cursor);
                out.push(el.into_any_element());
            }
        }
        for handle in Handle::ALL {
            let cursor = turned_cursor(shown(handle), place.turn);
            let side = (CROP_REACH, CROP_REACH);
            let el = area(cx, of(crop.own, handle), side, CropGrab::Edge(handle));
            out.push(el.cursor(cursor).into_any_element());
        }
        out
    }

    /// Draws the whole image of the picture cropped, unless that is done or
    /// it is being pulled.
    fn draw_whole(
        &mut self,
        crop: &Crop,
        drawing: &Drawing,
        scale: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let key = (crop.whole.w, crop.whole.h, scale);
        let done = self
            .pictures
            .whole
            .as_ref()
            .is_some_and(|(of, ..)| *of == key);
        let pulled = matches!(self.drag, Drag::Crop(_)) && self.pictures.whole.is_some();
        if done || pulled || self.pictures.drawing_whole {
            return;
        }
        let (w, h) = box_of(crop.whole, crop.place());
        let whole = whole_of(crop, drawing);
        let sheet = self.state.sheet();
        let marks = self.state.book.drawing_marks(
            sheet,
            &whole,
            (f64::from(w), f64::from(h)),
            FontBook::system(),
        );
        let Some(marks) = marks else {
            return;
        };
        self.pictures.drawing_whole = true;
        let id = crop.id;
        let draw = cx
            .background_executor()
            .spawn(async move { raster::draw(&marks, f64::from(scale), None, FontBook::system()) });
        cx.spawn_in(window, async move |this, cx| {
            let image = draw.await.map(super::shapes::image_of);
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.pictures.drawing_whole = false;
                if wb.pictures.crop.as_ref().is_some_and(|c| c.id == id) {
                    let new = image.map(|(image, rect)| (key, image, rect));
                    if let Some((_, old, _)) = std::mem::replace(&mut wb.pictures.whole, new) {
                        cx.drop_image(old, Some(window));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Lets go of the image of a crop that ended.
    pub(super) fn drop_whole(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pictures.crop.is_none()
            && let Some((_, image, _)) = self.pictures.whole.take()
        {
            cx.drop_image(image, Some(window));
        }
    }

    /// Draws the samples the ribbon and the open gallery show, unless they
    /// are there.
    pub(super) fn sync_samples(&mut self, window: &Window, cx: &mut Context<Self>) {
        let picture = self.on_picture();
        if !picture {
            self.pictures.styles = None;
        }
        // Of a shape only what is open is drawn: the ribbon has no more.
        let popup = self.pictures.popup.is_some();
        if matches!(
            self.pictures.popup,
            Some(Popup::Gallery(Gallery::NewWordArt))
        ) {
            // There may be nothing selected: its samples are of no drawing.
            let there = self.pictures.open.is_some();
            let none = letters_of(Gallery::NewWordArt, &[], LETTERS);
            if let Some(none) = none.filter(|_| !there) {
                self.draw_samples(Gallery::NewWordArt, true, &none, window, cx);
            }
            return;
        }
        let drawing = self.state.selected_drawing();
        let Some(drawing) = drawing.filter(|_| picture || popup).cloned() else {
            return;
        };
        let ribbon = picture.then_some(Gallery::Styles);
        let open = match self.pictures.popup {
            Some(Popup::Gallery(gallery)) => Some(gallery),
            _ => None,
        };
        for (gallery, slot) in [(ribbon, false), (open, true)] {
            let Some(gallery) = gallery else { continue };
            let Some(object) = drawing.kind.object() else {
                continue;
            };
            let kept = match slot {
                false => &self.pictures.styles,
                true => &self.pictures.open,
            };
            let there = kept
                .as_ref()
                .is_some_and(|s| s.gallery == gallery && Arc::ptr_eq(&s.of, object));
            if !there {
                self.draw_samples(gallery, slot, &drawing, window, cx);
            }
        }
    }

    fn draw_samples(
        &mut self,
        gallery: Gallery,
        open: bool,
        drawing: &Drawing,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(object) = drawing.kind.object().map(Arc::clone) else {
            return;
        };
        let of_text = gallery.is_of_text();
        let (w, h) = box_of(self.state.anchor_rect(&drawing.anchor), &object.place);
        // A line lying flat has no height of its own.
        let own = (w.max(1.), h.max(1.));
        let image = drawing.kind.image().cloned();
        let of_theme = self.state.book.theme().effects.clone();
        let now = shapes::edited(drawing, &[]).map(|d| d.kind);
        // No Glow of a shape with a shadow of the theme's gives it that
        // shadow for its own, which is no change to see.
        let kept = shapes::with_own_effects(drawing, &of_theme).map(|d| d.kind);
        let effects = object
            .picture()
            .map_or_else(Vec::new, |f| f.effects.clone());
        // Light a file has the picture drawn with is what it has, and none.
        let lum = object.picture().is_some_and(|f| {
            let mut lit = f.tones.iter().filter_map(|t| match t {
                Tone::Light { bright, .. } => Some(*bright),
                _ => None,
            });
            lit.any(|bright| bright != 0.7)
        });
        // The image they were made of is in the file.
        let before = (!effects.is_empty()).then(|| {
            let package = self.package();
            let package = package.as_ref().map(|p| p.as_slice());
            shapes::image_before(&self.state.book, self.state.sheet(), drawing, package)
        });
        let before = before.flatten();
        let choices: Vec<(Choice, bool)> = gallery
            .groups()
            .into_iter()
            .flat_map(|(_, choices)| choices)
            .map(|choice| {
                // One that would change nothing is what the picture has.
                let has = if choice.effects.is_empty() {
                    let new = shapes::edited_in(drawing, &choice.edits, &of_theme);
                    let new = new.map(|d| d.kind);
                    new.is_some() && (new == now || new == kept)
                } else {
                    let light = |e: &PictureEffect| matches!(e, PictureEffect::Light { .. });
                    let lit = lum && choice.effects.iter().any(light);
                    changed(&effects, &choice.effects) == effects && !lit
                };
                (choice, has)
            })
            .collect();
        // As large as fits in the cell, in its own proportions.
        let fit = (SAMPLE.0 / own.0).min(SAMPLE.1 / own.1);
        let (side, scale) = match of_text {
            true => (LETTERS, LETTERS_SCALE),
            false => ((own.0 * fit, own.1 * fit), SAMPLE.0 / SAMPLE_WIDTH),
        };
        let real = (side.0 / scale, side.1 / scale);
        let samples = Samples {
            gallery,
            of: Arc::clone(&object),
            choices: choices.clone(),
            images: Vec::new(),
            side,
        };
        match open {
            false => self.pictures.styles = Some(samples),
            true => self.pictures.open = Some(samples),
        }
        let asked: Vec<_> = choices.iter().map(|(c, _)| c.effects.clone()).collect();
        let had = effects;
        // A large image is made small once, not for each sample.
        let small = cx.background_executor().spawn(async move {
            let image = image?;
            let most = (real.0.ceil() as u32 * 2, real.1.ceil() as u32 * 2);
            let small = |image: Arc<Picture>| {
                let small = zcel_io::smaller_picture(&image, None, Some(most));
                small.map_or(image, |(p, _)| Arc::new(p))
            };
            let wide = |p: &Picture| p.pixel_size().map_or(1., |(w, _)| f64::from(w.max(1)));
            let before = before.and_then(|b| b.read()).map(|p| small(Arc::new(p)));
            let was = wide(&image);
            let now = small(image);
            let before = before.unwrap_or_else(|| Arc::clone(&now));
            let image = |effects: &[PictureEffect]| {
                if effects.is_empty() {
                    return Some(Arc::clone(&now));
                }
                // A blur is so many dots wide, of which there are fewer here.
                let mut effects = changed(&had, effects);
                for effect in &mut effects {
                    if let PictureEffect::Artistic { name, values } = effect
                        && name == "artisticBlur"
                    {
                        let radius = values.first().map_or(10, |v| v.1) as f64;
                        let radius = (radius * wide(&now) / was).ceil().max(2.);
                        *values = vec![("radius".to_owned(), radius as i64)];
                    }
                }
                raster::with_effects(&before, &effects, &now).map(Arc::new)
            };
            Some(
                asked
                    .iter()
                    .map(|effects| image(effects))
                    .collect::<Vec<_>>(),
            )
        });
        let (drawing, sheet) = (drawing.clone(), self.state.sheet());
        let pixels = f64::from(scale * window.scale_factor());
        cx.spawn_in(window, async move |this, cx| {
            let small = small.await;
            let Ok(marks) = this.update(cx, |wb, _| {
                let marks_of = |(n, (choice, _)): (usize, &(Choice, bool))| {
                    let image = small.as_ref().and_then(|all| all[n].as_ref());
                    let sample = match of_text {
                        true => letters_of(gallery, &choice.edits, real)?,
                        false => sample_of(&drawing, &choice.edits, &of_theme, image, real)?,
                    };
                    let size = (f64::from(real.0), f64::from(real.1));
                    let fonts = FontBook::system();
                    wb.state.book.drawing_marks(sheet, &sample, size, fonts)
                };
                choices
                    .iter()
                    .enumerate()
                    .map(marks_of)
                    .collect::<Vec<Option<Vec<Mark>>>>()
            }) else {
                return;
            };
            let draw = cx.background_executor().spawn(async move {
                let draw = |marks: Option<Vec<Mark>>| {
                    let raster = raster::draw(&marks?, pixels, None, FontBook::system())?;
                    let (image, rect) = super::shapes::image_of(raster);
                    Some((image, rect.map(|v| v as f32 * scale)))
                };
                marks.into_iter().map(draw).collect::<Vec<Sample>>()
            });
            let images = draw.await;
            let _ = this.update(cx, |wb, cx| {
                let slot = match open {
                    false => &mut wb.pictures.styles,
                    true => &mut wb.pictures.open,
                };
                if let Some(slot) = slot
                    && slot.gallery == gallery
                    && Arc::ptr_eq(&slot.of, &object)
                {
                    slot.images = images;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Which choices of the open gallery the drawing has.
    #[cfg(test)]
    pub(super) fn picture_samples_for_tests(&self) -> Vec<bool> {
        let open = self.pictures.open.as_ref().expect("a gallery is open");
        open.choices.iter().map(|(_, has)| *has).collect()
    }

    #[cfg(test)]
    pub(super) fn pick_effect_for_tests(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.pictures.open.as_ref().expect("a gallery is open");
        let choice = open.choices[nth].0.clone();
        self.pick_look(&choice, window, cx);
    }

    /// The picture styles the ribbon shows: their names, whether the
    /// picture has them, and how they look.
    pub(super) fn style_previews(&self) -> Vec<(Choice, bool, Div)> {
        let Some(samples) = &self.pictures.styles else {
            return Vec::new();
        };
        (0..samples.choices.len())
            .map(|n| {
                let (choice, has) = samples.choices[n].clone();
                (choice, has, sample_el(samples, n, 0.9))
            })
            .collect()
    }

    pub(super) fn render_picture_tools(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let top = self.bar_height() + 24.;
        let panel = match self.pictures.popup.as_ref()? {
            Popup::Gallery(gallery) => self.gallery_panel(*gallery, top, window, cx),
            Popup::Compress(how) => compress_panel(*how, top, window, cx),
        };
        Some(
            panel
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.pictures.focus)
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_picture_popup(window, cx);
                })),
        )
    }

    fn gallery_panel(
        &self,
        gallery: Gallery,
        top: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let columns = gallery.columns();
        // A pixel to spare: at 175% the cells round up, and the last of a
        // row went to the next.
        let width = columns as f32 * (CELL.0 + CELL_EXTRA) - 4. + 1.;
        let scroll = &self.pictures.scroll;
        let mut nth = 0;
        let groups = dialog::scrolled(scroll, || {
            gallery
                .groups()
                .into_iter()
                .map(|(label, choices)| {
                    let mut cells = Vec::new();
                    for choice in choices {
                        let samples = self.pictures.open.as_ref();
                        let has = samples
                            .and_then(|s| s.choices.get(nth))
                            .is_some_and(|c| c.1);
                        let look = div()
                            .w(px(CELL.0))
                            .h(px(CELL.1))
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .children(samples.map(|s| sample_el(s, nth, 1.)));
                        nth += 1;
                        let name = choice.name.clone();
                        let cell =
                            widgets::gallery_cell(name, has, columns, look, cx, move |t, w, cx| {
                                t.pick_look(&choice, w, cx);
                            });
                        cells.push(cell.into_any_element());
                    }
                    div()
                        .id(label)
                        .flex_none()
                        .pb_1()
                        .child(dialog::section(label))
                        .child(widgets::gallery(label, || cells).w(px(width)))
                })
                .collect::<Vec<_>>()
        });
        let extra = (gallery == Gallery::Color).then(|| {
            dialog::button("Set &Transparent Color", cx, |this, window, cx| {
                this.wait_for_color(window, cx);
            })
        });
        let close = dialog::default_button("Close", cx, Self::close_picture_popup);
        dialog::panel(gallery.title(), width + 40., top, window, cx)
            .child(dialog::scrolling("picture-gallery", scroll, LIST_H).children(groups))
            .child(
                div()
                    .mt_3()
                    .flex()
                    .flex_none()
                    .justify_between()
                    .gap_2()
                    .child(div().children(extra))
                    .child(close),
            )
    }

    fn set_compression(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Compression)) {
        if let Some(Popup::Compress(how)) = &mut self.pictures.popup {
            change(how);
        }
        cx.notify();
    }
}

/// The dialog of Compress Pictures.
fn compress_panel(
    how: Compression,
    top: f32,
    window: &Window,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let options = [
        dialog::checkbox(
            "&Apply only to this picture",
            how.selected,
            cx,
            |t, _, cx| {
                t.set_compression(cx, |how| how.selected = !how.selected);
            },
        ),
        dialog::checkbox(
            "&Delete cropped areas of pictures",
            how.cut,
            cx,
            |t, _, cx| {
                t.set_compression(cx, |how| how.cut = !how.cut);
            },
        ),
    ];
    let to = RESOLUTIONS.map(|(label, per_inch)| {
        dialog::choice(label, how.per_inch == per_inch, cx, move |t, _, cx| {
            t.set_compression(cx, |how| how.per_inch = per_inch);
        })
    });
    let to = dialog::group("Resolution", to)
        .flex_col()
        .items_start()
        .gap_1();
    let ok = dialog::default_button("OK", cx, move |t, window, cx| t.compress(how, window, cx));
    let cancel = dialog::button("Cancel", cx, Workbook::close_picture_popup);
    dialog::panel("Compress Pictures", 380., top, window, cx)
        .child(dialog::section("Compression options"))
        .child(div().flex().flex_col().gap_1().pb_2().children(options))
        .child(dialog::section("Resolution"))
        .child(to)
        .child(dialog::buttons([ok, cancel]))
}

/// The `n`th sample, or an empty place until it is drawn.
fn sample_el(samples: &Samples, n: usize, by: f32) -> Div {
    let (w, h) = (samples.side.0 * by, samples.side.1 * by);
    let image = samples.images.get(n).cloned().flatten();
    let paint = image.map(|(image, rect)| {
        canvas(
            |_, _, _| {},
            move |frame: Bounds<Pixels>, (), window, _| {
                let [x, y, w, h] = rect.map(|v| px(v * by));
                let place = Bounds::new(frame.origin + point(x, y), size(w, h));
                let _ = window.paint_image(place, place, gpui::Corners::default(), image, 0, false);
            },
        )
        .size_full()
    });
    div().flex_none().w(px(w)).h(px(h)).children(paint)
}

/// The outline of what a picture shows its image in, `own` large, put
/// through `at`.
fn outline_of(
    drawing: &Drawing,
    own: Rect,
    at: impl Fn((f32, f32)) -> (f32, f32),
) -> Vec<Vec<Segment>> {
    let Some(ObjectKind::Shape(shape)) = drawing.kind.object().map(|o| &o.kind) else {
        return Vec::new();
    };
    let outline = shape.geometry.outline(f64::from(own.w), f64::from(own.h));
    let at = |(x, y): (f64, f64)| {
        let (x, y) = at((own.x + x as f32, own.y + y as f32));
        (f64::from(x), f64::from(y))
    };
    let placed = |segment: &Segment| match *segment {
        Segment::Move(p) => Segment::Move(at(p)),
        Segment::Line(p) => Segment::Line(at(p)),
        Segment::Cubic(a, b, p) => Segment::Cubic(at(a), at(b), at(p)),
        Segment::Close => Segment::Close,
    };
    // Shades of a shape's faces lie over the first path.
    let first = outline.paths.iter().take(1);
    first
        .map(|path| path.segments.iter().map(placed).collect())
        .collect()
}

fn add_outline(
    to: &mut gpui::PathBuilder,
    outline: &[Vec<Segment>],
    at: &impl Fn((f32, f32)) -> Point<Pixels>,
) {
    let at = |(x, y): (f64, f64)| at((x as f32, y as f32));
    for segment in outline.iter().flatten() {
        match *segment {
            Segment::Move(p) => to.move_to(at(p)),
            Segment::Line(p) => to.line_to(at(p)),
            Segment::Cubic(a, b, p) => to.cubic_bezier_to(at(p), at(a), at(b)),
            Segment::Close => to.close(),
        }
    }
}

/// The black marks at a corner, `here`, between the corners `before` and
/// `after`, and in the middle of the side to the one after.
fn crop_marks(
    marks: &mut gpui::PathBuilder,
    before: (f32, f32),
    here: (f32, f32),
    after: (f32, f32),
    to: &impl Fn((f32, f32)) -> Point<Pixels>,
) {
    let along = |from: (f32, f32), way: (f32, f32), by: f32| {
        let (dx, dy) = (way.0 - from.0, way.1 - from.1);
        let long = dx.hypot(dy).max(1e-3);
        let by = by.min(long / 3.);
        (from.0 + dx / long * by, from.1 + dy / long * by)
    };
    marks.move_to(to(along(here, before, CROP_MARK)));
    marks.line_to(to(here));
    marks.line_to(to(along(here, after, CROP_MARK)));
    let middle = ((here.0 + after.0) / 2., (here.1 + after.1) / 2.);
    marks.move_to(to(along(middle, here, CROP_MARK / 2.)));
    marks.line_to(to(along(middle, after, CROP_MARK / 2.)));
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::key_bindings;

    /// A window with a picture 120 by 80 at 200, 100, selected.
    fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(size(px(1400.), px(900.)));
        let image = raster::Raster {
            width: 60,
            height: 40,
            rect: [0.; 4],
            rgba: [200, 30, 30, 255].repeat(60 * 40),
        };
        let image = Picture::from_bytes(image.png().unwrap(), None).unwrap();
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
            wb.update(cx, |s| {
                s.insert_picture(image, None);
                let id = s.selected_drawing().unwrap().id;
                let rect = Rect {
                    x: 200.,
                    y: 100.,
                    w: 120.,
                    h: 80.,
                };
                s.place_drawing(id, rect);
            });
        });
        // The fonts are read, the picture laid out and then drawn.
        for _ in 0..3 {
            vcx.run_until_parked();
            wb.update(vcx, |_, cx| cx.notify());
        }
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn drag(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
        let [from, to] = [from, to].map(|(x, y)| {
            wb.read_with(vcx, |wb, _| {
                let (w, h) = wb.header_size();
                point(px(wb.grid_left() + w + x), px(wb.grid_top() + h + y))
            })
        });
        let keys = Modifiers::default();
        vcx.simulate_mouse_down(from, MouseButton::Left, keys);
        vcx.simulate_mouse_move(to, MouseButton::Left, keys);
        vcx.simulate_mouse_up(to, MouseButton::Left, keys);
        vcx.run_until_parked();
    }

    fn shown(wb: &Workbook) -> ([i32; 4], [f64; 4]) {
        let id = wb.state.selected_drawing().unwrap().id;
        let (_, object, own) = wb.state.picture_box(id).unwrap();
        let crop = object.picture().unwrap().crop;
        (
            [own.x, own.y, own.w, own.h].map(|v| v.round() as i32),
            crop.map(|v| (v * 1000.).round() / 1000.),
        )
    }

    #[gpui::test]
    fn a_picture_is_cropped_by_its_black_handles(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        vcx.dispatch_action(CropPicture);
        vcx.run_until_parked();
        let facts = wb.read_with(vcx, |wb, _| wb.ribbon_facts_for_tests());
        assert!(facts.cropping);
        assert!(crate::ribbon::facts::turned(&facts).enabled);
        // Its left side to a quarter, then the image 12 to the left.
        drag(&wb, vcx, (200., 140.), (230., 140.));
        drag(&wb, vcx, (280., 160.), (268., 160.));
        wb.read_with(vcx, |wb, _| {
            assert_eq!(shown(wb), ([200, 100, 120, 80], [0.; 4]), "not yet");
        });
        vcx.simulate_keystrokes("shift-left enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.pictures.crop.is_none());
            assert_eq!(
                shown(wb),
                ([230, 100, 89, 80], [0.35, 0., -0.092, 0.]),
                "the right side one in, the image twelve left"
            );
        });
        // All of it is one step.
        vcx.dispatch_action(crate::workbook::Undo);
        wb.update(vcx, |wb, cx| {
            let id = wb.state.drawings().next().unwrap().id;
            wb.update(cx, |s| s.select_drawing(Some(id)));
        });
        wb.read_with(vcx, |wb, _| {
            assert_eq!(shown(wb), ([200, 100, 120, 80], [0.; 4]));
        });
        // A press on the cells ends it too.
        vcx.dispatch_action(CropPicture);
        vcx.run_until_parked();
        drag(&wb, vcx, (260., 180.), (260., 160.));
        drag(&wb, vcx, (30., 300.), (30., 300.));
        wb.update(vcx, |wb, cx| {
            assert!(wb.pictures.crop.is_none());
            let id = wb.state.drawings().next().unwrap().id;
            wb.update(cx, |s| s.select_drawing(Some(id)));
            assert_eq!(shown(wb).1, [0., 0., 0., 0.25]);
        });
    }

    #[gpui::test]
    fn wordart_is_inserted_styled_and_bent(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        let open = |vcx: &mut VisualTestContext, gallery: Gallery| {
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_gallery(gallery, window, cx);
            });
            vcx.run_until_parked();
        };
        let pick = |vcx: &mut VisualTestContext, name: &str| {
            wb.update_in(vcx, |wb, window, cx| {
                let samples = wb.pictures.open.as_ref().expect("a gallery is open");
                let drawn = samples.images.iter().filter(|i| i.is_some()).count();
                assert_eq!(drawn, samples.choices.len(), "{name}");
                let mut all = samples.choices.iter();
                let choice = all.find(|(c, _)| c.name == name).unwrap().0.clone();
                wb.pick_look(&choice, window, cx);
            });
            vcx.run_until_parked();
        };
        let say = |wb: &Workbook| {
            let id = wb.state.selected_drawing().unwrap().id;
            wb.state.shape_text(id).unwrap()
        };
        // A picture has no text to style, nor has nothing at all.
        open(vcx, Gallery::WordArt);
        wb.read_with(vcx, |wb, _| assert!(!wb.is_modal()));
        open(vcx, Gallery::NewWordArt);
        pick(vcx, "Fill: Accent color 2; Outline: Accent color 2");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.drawings().count(), 2);
            assert_eq!(say(wb), "Your text here");
        });
        // Its words are selected: what is typed takes their place.
        vcx.simulate_input("Sale");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert_eq!(say(wb), "Sale"));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        for (gallery, name) in [
            (Gallery::WordArt, "Fill: Accent color 1; Shadow"),
            (Gallery::TextShadow, "Offset: Bottom Right"),
            (Gallery::TextReflection, "Half Reflection: Touching"),
            (Gallery::TextGlow, "Glow: 5 point; Accent color 2"),
            (Gallery::Transform, "Arch"),
        ] {
            let steps = wb.read_with(vcx, |wb, _| wb.state.undo_len());
            open(vcx, gallery);
            pick(vcx, name);
            wb.read_with(vcx, |wb, _| {
                assert_eq!(wb.state.undo_len(), steps + 1, "{name}");
            });
            // The gallery says which it has now.
            open(vcx, gallery);
            wb.update_in(vcx, |wb, window, cx| {
                let choices = &wb.pictures.open.as_ref().unwrap().choices;
                let has = choices.iter().filter(|(_, has)| *has);
                let has: Vec<_> = has.map(|(c, _)| c.name.clone()).collect();
                assert_eq!(has, [name]);
                wb.close_picture_popup(window, cx);
            });
        }
        // Bent text is typed in flat, and bent again afterwards.
        wb.update_in(vcx, |wb, window, cx| {
            let id = wb.state.selected_drawing().unwrap().id;
            assert!(wb.state.shape_unbent(id).is_some());
            assert!(wb.type_in_shape(id, Some("!"), window, cx));
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let id = wb.state.selected_drawing().unwrap().id;
            assert_eq!(say(wb), "Sale!");
            assert!(wb.state.shape_unbent(id).is_some(), "still bent");
        });
        // Marked as final, the workbook takes no more.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.set_final(true);
            })
        });
        open(vcx, Gallery::NewWordArt);
        wb.update_in(vcx, |wb, window, cx| {
            let style = ShapeEdit::WordArt(Some(shapes::wordart_styles()[0]));
            wb.pictures.popup = Some(Popup::Gallery(Gallery::NewWordArt));
            wb.pick_look(&Choice::new("", style), window, cx);
            assert_eq!(wb.state.drawings().count(), 2);
        });
    }

    #[gpui::test]
    fn galleries_show_and_give_a_picture_its_looks(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        for gallery in [
            Gallery::Styles,
            Gallery::Corrections,
            Gallery::Color,
            Gallery::Transparency,
            Gallery::Artistic,
            Gallery::Shadow,
            Gallery::Reflection,
            Gallery::Glow,
            Gallery::SoftEdges,
        ] {
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_gallery(gallery, window, cx);
            });
            vcx.run_until_parked();
            wb.update_in(vcx, |wb, window, cx| {
                assert!(wb.is_modal(), "{gallery:?}");
                let samples = wb.pictures.open.as_ref().unwrap();
                assert_eq!(samples.images.len(), samples.choices.len());
                assert!(samples.images.iter().all(Option::is_some), "{gallery:?}");
                let has = samples.choices.iter().filter(|(_, has)| *has).count();
                // One of each kind it has.
                let plain = match gallery {
                    Gallery::Styles => 0,
                    Gallery::Corrections => 2,
                    Gallery::Color => 3,
                    _ => 1,
                };
                assert_eq!(has, plain, "{gallery:?} says what the picture has");
                wb.close_picture_popup(window, cx);
            });
        }
        // The ribbon shows the styles on the picture.
        wb.read_with(vcx, |wb, _| assert_eq!(wb.style_previews().len(), 28));
        let pick = |vcx: &mut VisualTestContext, gallery: Gallery, name: &str| {
            let groups = gallery.groups().into_iter().flat_map(|(_, all)| all);
            let choice = groups.into_iter().find(|c| c.name == name).unwrap();
            wb.update_in(vcx, |wb, window, cx| wb.pick_look(&choice, window, cx));
            vcx.run_until_parked();
        };
        pick(vcx, Gallery::Color, "Grayscale");
        pick(vcx, Gallery::Transparency, "Transparency: 50%");
        wb.read_with(vcx, |wb, _| {
            let drawing = wb.state.selected_drawing().unwrap();
            let fill = drawing.kind.object().unwrap().picture().unwrap();
            assert_eq!(fill.alpha, 0.5);
            assert_eq!(fill.tones.len(), 1);
            assert!(drawing.kind.plain_picture().is_none());
        });
        let effects = |wb: &Workbook| {
            let drawing = wb.state.selected_drawing().unwrap();
            let fill = drawing.kind.object().unwrap().picture().unwrap();
            fill.effects.clone()
        };
        pick(vcx, Gallery::Corrections, "Sharpen: 25%");
        pick(vcx, Gallery::Color, "Saturation: 33%");
        wb.update_in(vcx, |wb, window, cx| {
            let two = [
                PictureEffect::Sharpen(0.25),
                PictureEffect::Saturation(0.33),
            ];
            assert_eq!(effects(wb), two);
            wb.open_gallery(Gallery::Color, window, cx);
        });
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            let samples = wb.pictures.open.as_ref().unwrap();
            assert!(samples.images.iter().all(Option::is_some));
            let has = samples.choices.iter().filter(|(_, has)| *has);
            let has: Vec<_> = has.map(|(c, _)| c.name.to_string()).collect();
            assert_eq!(has, ["Saturation: 33%", "Temperature: 6500 K", "Grayscale"]);
            wb.close_picture_popup(window, cx);
        });
        vcx.dispatch_action(ResetPicture);
        wb.read_with(vcx, |wb, _| {
            assert_eq!(effects(wb), []);
            let drawing = wb.state.selected_drawing().unwrap();
            assert!(drawing.kind.plain_picture().is_some());
        });
    }

    /// Changes to a large picture asked for one after the other are all
    /// made, on another thread, each a step of its own.
    #[gpui::test]
    fn a_large_picture_is_changed_off_the_windows_thread(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        let image = raster::Raster {
            width: 900,
            height: 700,
            rect: [0.; 4],
            rgba: [200, 30, 30, 255].repeat(900 * 700),
        };
        let image = Picture::from_bytes(image.png().unwrap(), None).unwrap();
        let effects = |wb: &Workbook| {
            let drawing = wb.state.selected_drawing().unwrap();
            let fill = drawing.kind.object().unwrap().picture().unwrap();
            fill.effects.clone()
        };
        let steps = wb.update_in(vcx, |wb, _, cx| {
            wb.show_other_picture(image, cx);
            let steps = wb.state.undo_len();
            let grey = PictureChange::Effects(vec![PictureEffect::Saturation(0.)]);
            wb.change_images(grey, cx);
            let warm = PictureChange::Effects(vec![PictureEffect::Temperature(4700.)]);
            wb.change_images(warm, cx);
            // Of a slider only the last place is made.
            for bright in [10., 20., 30.] {
                let light = PictureChange::Format(What::Brightness, Value::Number(bright));
                wb.change_images(light, cx);
            }
            let contrast = PictureChange::Format(What::Contrast, Value::Number(-20.));
            wb.change_images(contrast, cx);
            assert_eq!(effects(wb), [], "not yet");
            steps
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let all = [
                PictureEffect::Temperature(4700.),
                PictureEffect::Saturation(0.),
                PictureEffect::Light {
                    bright: 0.3,
                    contrast: -0.2,
                },
            ];
            assert_eq!(effects(wb), all);
            assert_eq!(wb.state.undo_len(), steps + 4);
        });
    }

    #[gpui::test]
    fn a_picture_turns_by_its_handle_and_pictures_are_compressed(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        drag(&wb, vcx, (260., 78.), (400., 140.));
        wb.read_with(vcx, |wb, _| {
            let drawing = wb.state.selected_drawing().unwrap();
            assert_eq!(drawing.kind.object().unwrap().place.turn, 90.);
        });
        vcx.dispatch_action(CompressPictures);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            assert!(wb.is_modal());
            wb.set_compression(cx, |how| how.per_inch = Some(12.));
            let Some(Popup::Compress(how)) = &wb.pictures.popup else {
                panic!("no dialog");
            };
            wb.compress(*how, window, cx);
        });
        wb.read_with(vcx, |wb, _| {
            let image = wb.state.selected_drawing().unwrap().kind.image().cloned();
            assert_eq!(image.unwrap().pixel_size(), Some((15, 10)));
        });
    }
}
