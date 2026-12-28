//! Making and changing shapes: the Shapes gallery and drawing with it, the
//! galleries of the Shape Format tab, the handles that turn a shape and
//! change its form, several drawings selected at once, and the commands
//! that arrange them.

use gpui::{
    Action, Bounds, Context, Div, FocusHandle, MenuItem, MouseButton, MouseDownEvent, Pixels,
    Point, ScrollHandle, SharedString, Stateful, Window, actions, canvas, div, point, prelude::*,
    px,
};
use zcel_core::shape::color::{ColorChange, ShapeColor};
use zcel_core::shape::gallery::{GALLERY, GalleryShape, TEXT_BOX};
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::mark::{Affine, Segment};
use zcel_core::shape::{Fill, Object, Place};
use zcel_core::{Color, Drawing, DrawingId};
use zcel_io::shapes::{LetterEdit, ShapeEdit, ThemeStyle};

use super::document::Notice;
use super::shape_text::Typing;
use super::{Cancel, Confirm, Drag, EditCell, WordLeft, WordRight, Workbook};
use super::{MoveDown, MoveLeft, MoveRight, MoveUp, SelectDown, SelectLeft, SelectRight, SelectUp};
use super::{colors, dialog, tokens, widgets};
use crate::state::{AlignWay, Handle, Rect, SHAPE_SIDE, Snaps};
use crate::workbook::tokens::TokenStyle;

actions!(
    zcel,
    [
        /// Open the galleries of shapes and of their looks.
        ShapesGallery,
        ChangeShapeGallery,
        ShapeStylesGallery,
        ShapeFillGallery,
        ShapeOutlineGallery,
        /// Give the selected shapes the colour chosen last.
        ApplyShapeFill,
        ApplyShapeOutline,
        ShapeTextGallery,
        ApplyShapeText,
        TextOutlineGallery,
        ApplyTextOutline,
        DrawTextBox,
        EditShapeText,
        /// Type in the Size boxes of the ribbon.
        TypeShapeHeight,
        TypeShapeWidth,
        BringForward,
        SendBackward,
        GroupDrawings,
        RegroupDrawings,
        UngroupDrawings,
        ToggleSnapToGrid,
        ToggleSnapToShape,
        FlipShapeVertical,
        FlipShapeHorizontal
    ]
);

/// Lines up the selected drawings.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct AlignDrawings {
    pub way: AlignWay,
}

/// Turns the selected shapes, clockwise.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct TurnShapes {
    pub degrees: i32,
}

/// Changes the line of the selected shapes.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetShapeLine {
    pub line: ShapeLine,
}

/// A choice of the Shape Outline menus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ShapeLine {
    /// In quarters of a point.
    Width(u32),
    /// By DrawingML's name.
    Dash(&'static str),
    Heads(Option<&'static str>, Option<&'static str>),
}

/// Excel's weights, in quarters of a point.
const WEIGHTS: [(&str, u32); 9] = [
    ("\u{bc} pt", 1),
    ("\u{bd} pt", 2),
    ("\u{be} pt", 3),
    ("1 pt", 4),
    ("1\u{bd} pt", 6),
    ("2\u{bc} pt", 9),
    ("3 pt", 12),
    ("4\u{bd} pt", 18),
    ("6 pt", 24),
];
const DASHES: [(&str, &str); 8] = [
    ("Solid", "solid"),
    ("Round Dot", "sysDot"),
    ("Square Dot", "sysDash"),
    ("Dash", "dash"),
    ("Dash Dot", "dashDot"),
    ("Long Dash", "lgDash"),
    ("Long Dash Dot", "lgDashDot"),
    ("Long Dash Dot Dot", "lgDashDotDot"),
];
type Head = Option<&'static str>;
const HEADS: [(&str, Head, Head); 7] = [
    ("No Arrows", None, None),
    ("Arrow at the End", None, Some("triangle")),
    ("Arrow at the Start", Some("triangle"), None),
    ("Arrows at Both Ends", Some("triangle"), Some("triangle")),
    ("Open Arrow at the End", None, Some("arrow")),
    ("Dot to Arrow", Some("oval"), Some("triangle")),
    ("Dots at Both Ends", Some("oval"), Some("oval")),
];

/// The theme's colours as Excel's palette orders them: the place of each
/// in the theme as files number it, and its name.
const THEME: [(u8, &str); 10] = [
    (0, "Background 1"),
    (1, "Text 1"),
    (2, "Background 2"),
    (3, "Text 2"),
    (4, "Accent 1"),
    (5, "Accent 2"),
    (6, "Accent 3"),
    (7, "Accent 4"),
    (8, "Accent 5"),
    (9, "Accent 6"),
];
pub(super) const STANDARD: [(&str, u32); 10] = [
    ("Dark Red", 0xC0_0000),
    ("Red", 0xFF_0000),
    ("Orange", 0xFF_C000),
    ("Yellow", 0xFF_FF00),
    ("Light Green", 0x92_D050),
    ("Green", 0x00_B050),
    ("Light Blue", 0x00_B0F0),
    ("Blue", 0x00_70C0),
    ("Dark Blue", 0x00_2060),
    ("Purple", 0x70_30A0),
];

const DIALOG_CONTEXT: &str = "StyleDialog";
/// A cell of the Shapes gallery, how many go in a row, and how large the
/// shape in it is.
const SHAPE_CELL: f32 = 22.;
const SHAPE_COLUMNS: usize = 12;
const SHAPE_ICON: f32 = 16.;
/// What `widgets::gallery` leaves between cells, with a cell's border on
/// both sides.
const CELL_EXTRA: f32 = 4. + 2.;
const STYLE_CELL: (f32, f32) = (46., 30.);
const STYLE_COLUMNS: usize = 7;
const LIST_H: f32 = 460.;
/// The handle that turns a shape: how far it is over the shape, and its
/// side and that of the handles that change the shape's form.
const TURN_UP: f32 = 22.;
const GRIP: f32 = 9.;
/// Shift turns by steps of this many degrees.
const TURN_STEP: f64 = 15.;
/// What Shift with an arrow makes a side longer by.
const KEY_STEP: f32 = 1.1;
/// A press that moves less than this is a click.
const CLICK: f32 = 3.;

/// A gallery or dialog for shapes.
enum Popup {
    /// The Shapes gallery: to draw one, or to make the selected ones
    /// another.
    Shapes {
        change: bool,
    },
    Styles,
    Paint(Paint),
}

/// What of a shape a palette colours.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Paint {
    Fill,
    Line,
    /// Its text (WordArt Styles' Text Fill).
    Text,
    /// The line around its letters (Text Outline).
    TextLine,
}

/// What of the making and changing of shapes is going on in a window.
pub(super) struct ShapeTools {
    popup: Option<Popup>,
    scroll: ScrollHandle,
    pub(super) focus: FocusHandle,
    /// The shape the next drag on the sheet draws.
    pub(super) draws: Option<GalleryShape>,
    fill: ShapeColor,
    line: ShapeColor,
    text: ShapeColor,
    text_line: ShapeColor,
    /// A shape shown otherwise than the book has it while it is dragged,
    /// what the drag has done to it, and a number for each such look.
    preview: Option<(Drawing, ShapeEdit)>,
    looks: u64,
    /// One of several selected was pressed (or one, with a key that adds
    /// to the selection): let go where it was, the press chooses.
    pressed: Option<(DrawingId, bool)>,
    /// The text box just made, which the next frame gives the keyboard.
    pub(super) starts: Option<DrawingId>,
    pub(super) typing: Option<Typing>,
    pub(super) text_focus: FocusHandle,
}

impl ShapeTools {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            popup: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            draws: None,
            fill: ShapeColor::theme(4),
            line: ShapeColor::theme(4),
            text: ShapeColor::theme(1),
            text_line: ShapeColor::theme(4),
            preview: None,
            looks: 0,
            pressed: None,
            starts: None,
            typing: None,
            text_focus: cx.focus_handle(),
        }
    }

    /// A drag ended outside the window: what it showed is taken back.
    pub(super) fn let_go(&mut self) {
        self.preview = None;
    }

    pub(super) fn is_modal(&self) -> bool {
        self.popup.is_some()
    }

    /// Drawing `id` as a drag shows it, with a number no other look of it
    /// has.
    pub(super) fn previewed(&self, id: DrawingId) -> Option<(&Drawing, u64)> {
        let (drawing, _) = self.preview.as_ref().filter(|(d, _)| d.id == id)?;
        Some((drawing, u64::MAX - self.looks))
    }
}

/// What the windows open snap to, for the next one to open.
struct SharedSnaps(Snaps);
impl gpui::Global for SharedSnaps {}

pub(super) fn shared_snaps(cx: &gpui::App) -> Snaps {
    let shared = cx.try_global::<SharedSnaps>();
    shared.map(|s| s.0).unwrap_or_default()
}

/// The menu of Align.
pub fn align_menu(f: &crate::ribbon::facts::Facts) -> Vec<MenuItem> {
    let selected = f.objects_selected;
    // Excel greys both snaps where no drawing can be moved.
    let still = f.sheet_protected || f.grouped;
    let item = |name: &'static str, way| {
        let least = if matches!(way, AlignWay::Across | AlignWay::Down) {
            3
        } else {
            2
        };
        MenuItem::action(name, AlignDrawings { way }).disabled(selected < least)
    };
    vec![
        item("Align Left", AlignWay::Left),
        item("Align Center", AlignWay::Center),
        item("Align Right", AlignWay::Right),
        MenuItem::separator(),
        item("Align Top", AlignWay::Top),
        item("Align Middle", AlignWay::Middle),
        item("Align Bottom", AlignWay::Bottom),
        MenuItem::separator(),
        item("Distribute Horizontally", AlignWay::Across),
        item("Distribute Vertically", AlignWay::Down),
        MenuItem::separator(),
        MenuItem::action("Snap to Grid", ToggleSnapToGrid)
            .checked(f.snaps.grid)
            .disabled(still),
        MenuItem::action("Snap to Shape", ToggleSnapToShape)
            .checked(f.snaps.shapes)
            .disabled(still),
        MenuItem::action("View Gridlines", super::ToggleGridlines).checked(f.gridlines),
    ]
}

/// The menu of Group.
pub fn group_menu(f: &crate::ribbon::facts::Facts) -> Vec<MenuItem> {
    vec![
        MenuItem::action("Group", GroupDrawings).disabled(!f.can_group),
        MenuItem::action("Regroup", RegroupDrawings).disabled(!f.can_regroup),
        MenuItem::action("Ungroup", UngroupDrawings).disabled(!f.can_ungroup),
    ]
}

/// The menu of Rotate.
pub fn rotate_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Rotate Right 90\u{b0}", TurnShapes { degrees: 90 }),
        MenuItem::action("Rotate Left 90\u{b0}", TurnShapes { degrees: -90 }),
        MenuItem::action("Flip Vertical", FlipShapeVertical),
        MenuItem::action("Flip Horizontal", FlipShapeHorizontal),
    ]
}

/// The menu of Shape Outline: its palette, then what the line is.
pub fn outline_menu() -> Vec<MenuItem> {
    let heads = HEADS.map(|(name, start, end)| {
        let line = ShapeLine::Heads(start, end);
        MenuItem::action(name, SetShapeLine { line })
    });
    let mut items = line_menus();
    items.push(MenuItem::submenu(gpui::Menu {
        disabled: false,
        name: "Arrows".into(),
        items: heads.into(),
    }));
    items
}

/// What the outline of a shape and that of a picture have to choose.
pub(super) fn line_menus() -> Vec<MenuItem> {
    let line = |name: &'static str, line| MenuItem::action(name, SetShapeLine { line });
    let submenu = |name: &'static str, items: Vec<MenuItem>| {
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: name.into(),
            items,
        })
    };
    let weights = WEIGHTS.map(|(name, w)| line(name, ShapeLine::Width(w)));
    let dashes = DASHES.map(|(name, d)| line(name, ShapeLine::Dash(d)));
    vec![
        MenuItem::action("Outline Colors\u{2026}", ShapeOutlineGallery),
        MenuItem::separator(),
        submenu("Weight", weights.into()),
        submenu("Dashes", dashes.into()),
    ]
}

/// A colour of the theme lighter or darker, by Excel's names: the row of
/// the palette under the colour itself, from 1.
fn shade_of(theme: u8, row: usize) -> (&'static str, ShapeColor) {
    use ColorChange::{LumMod, LumOff};
    let lighter = |share: f64| vec![LumMod(1. - share), LumOff(share)];
    let darker = |share: f64| vec![LumMod(1. - share)];
    let (name, changes) = match (theme, row) {
        (0, 1) => ("Darker 5%", darker(0.05)),
        (0, 2) => ("Darker 15%", darker(0.15)),
        (0, 3) => ("Darker 25%", darker(0.25)),
        (0, 4) => ("Darker 35%", darker(0.35)),
        (0, _) => ("Darker 50%", darker(0.5)),
        (1, 1) => ("Lighter 50%", lighter(0.5)),
        (1, 2) => ("Lighter 35%", lighter(0.35)),
        (1, 3) => ("Lighter 25%", lighter(0.25)),
        (1, 4) => ("Lighter 15%", lighter(0.15)),
        (1, _) => ("Lighter 5%", lighter(0.05)),
        (2, 1) => ("Darker 10%", darker(0.1)),
        (2, 2) => ("Darker 25%", darker(0.25)),
        (2, 3) => ("Darker 50%", darker(0.5)),
        (2, 4) => ("Darker 75%", darker(0.75)),
        (2, _) => ("Darker 90%", darker(0.9)),
        (3, 1) => ("Lighter 90%", lighter(0.9)),
        (3, 2) => ("Lighter 75%", lighter(0.75)),
        (3, 3) => ("Lighter 50%", lighter(0.5)),
        (3, 4) => ("Lighter 25%", lighter(0.25)),
        (3, _) => ("Lighter 10%", lighter(0.1)),
        (_, 1) => ("Lighter 80%", lighter(0.8)),
        (_, 2) => ("Lighter 60%", lighter(0.6)),
        (_, 3) => ("Lighter 40%", lighter(0.4)),
        (_, 4) => ("Darker 25%", darker(0.25)),
        _ => ("Darker 50%", darker(0.5)),
    };
    let color = ShapeColor {
        changes,
        ..ShapeColor::theme(theme)
    };
    (name, color)
}

/// The palette's colours of the theme by their names, a row of ten at a
/// time.
pub(super) fn theme_palette() -> Vec<(String, ShapeColor)> {
    let mut out: Vec<(String, ShapeColor)> = THEME
        .iter()
        .map(|(theme, name)| ((*name).to_owned(), ShapeColor::theme(*theme)))
        .collect();
    for row in 1..=5 {
        out.extend(THEME.iter().map(|(theme, name)| {
            let (shade, color) = shade_of(*theme, row);
            (format!("{name}, {shade}"), color)
        }));
    }
    out
}

/// The looks of Excel's Quick Styles, a row of seven at a time: in the
/// text's colour, then in the six accents.
fn quick_styles() -> Vec<(String, ThemeStyle)> {
    let rows = [
        "Colored Outline",
        "Colored Fill",
        "Light 1 Outline, Colored Fill",
        "Subtle Effect",
        "Moderate Effect",
        "Intense Effect",
    ];
    let mut out = Vec::new();
    for (row, name) in rows.into_iter().enumerate() {
        for column in 0..7u8 {
            let (theme, of) = match column {
                0 => (1, "Black, Dark 1".to_owned()),
                n => (3 + n, format!("Accent {n}")),
            };
            let color = ShapeColor::theme(theme);
            let (light, dark) = (ShapeColor::theme(0), ShapeColor::theme(1));
            let shaded = ShapeColor {
                changes: vec![ColorChange::Shade(0.15)],
                ..color.clone()
            };
            let (line, fill, effect, text) = match row {
                0 => ((2, color.clone()), (1, light), 0, dark),
                1 => ((2, shaded), (1, color.clone()), 0, light),
                2 => ((3, light.clone()), (1, color.clone()), 1, light),
                3 => ((1, color.clone()), (2, color.clone()), 1, dark),
                4 => ((1, color.clone()), (3, color.clone()), 2, light),
                _ => ((0, color.clone()), (3, color.clone()), 3, light),
            };
            let style = ThemeStyle {
                line,
                fill,
                effect,
                text,
            };
            out.push((format!("{name} - {of}"), style));
        }
    }
    out
}

/// The outline of a shape `w` by `h` pixels large, as lines and curves.
fn outline_path(
    shape: GalleryShape,
    (w, h): (f32, f32),
    flips: (bool, bool),
    origin: Point<Pixels>,
) -> Vec<gpui::Path<Pixels>> {
    let outline = Geometry::preset(shape.preset).outline(f64::from(w), f64::from(h));
    let at = |(x, y): (f64, f64)| {
        let x = if flips.0 { f64::from(w) - x } else { x };
        let y = if flips.1 { f64::from(h) - y } else { y };
        origin + point(px(x as f32), px(y as f32))
    };
    let mut out = Vec::new();
    let mut ends = None;
    for path in outline.paths.iter().filter(|p| p.stroke) {
        let mut line = gpui::PathBuilder::stroke(px(1.));
        let mut last = (0., 0.);
        for segment in &path.segments {
            match *segment {
                Segment::Move(p) => {
                    line.move_to(at(p));
                    ends.get_or_insert((p, p)).1 = p;
                    last = p;
                }
                Segment::Line(p) => {
                    line.line_to(at(p));
                    last = p;
                }
                Segment::Cubic(a, b, p) => {
                    line.cubic_bezier_to(at(p), at(a), at(b));
                    last = p;
                }
                Segment::Close => line.close(),
            }
        }
        if let Some(ends) = &mut ends {
            ends.1 = last;
        }
        out.extend(line.build().ok());
    }
    // The heads of an arrow, which are not of its geometry.
    if let Some((start, end)) = ends {
        let straight = shape.preset == "straightConnector1";
        let across = (f64::from(w), 0.);
        let mut head = |tip: (f64, f64), way: (f64, f64)| {
            let long = way.0.hypot(way.1).max(1e-6);
            let (x, y) = (way.0 / long * 4., way.1 / long * 4.);
            let mut line = gpui::PathBuilder::stroke(px(1.));
            line.move_to(at((tip.0 - x + y, tip.1 - y - x)));
            line.line_to(at(tip));
            line.line_to(at((tip.0 - x - y, tip.1 - y + x)));
            out.extend(line.build().ok());
        };
        let way = if straight {
            (end.0 - start.0, end.1 - start.1)
        } else {
            across
        };
        if shape.heads.1 {
            head(end, way);
        }
        if shape.heads.0 {
            head(start, (-way.0, -way.1));
        }
    }
    out
}

/// A shape as its gallery cell shows it.
fn shape_icon(shape: GalleryShape) -> Div {
    let paint = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window, _| {
            let flat = (SHAPE_CELL - SHAPE_ICON) / 2.;
            let origin = bounds.origin + point(px(flat), px(flat + 1.));
            for path in outline_path(shape, (SHAPE_ICON, SHAPE_ICON - 2.), (false, false), origin) {
                window.paint_path(path, colors::fg1());
            }
        },
    );
    let letter = shape.text_box.then(|| {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .type_caption()
            .child("A")
    });
    div()
        .relative()
        .size(px(SHAPE_CELL))
        .child(paint.size_full())
        .children(letter)
}

/// The rectangle and the flips of a shape drawn from `from` to `to`. With
/// `even` it is as wide as it is high, and a line goes level, upright or
/// halfway.
pub(super) fn drawn_rect(
    shape: GalleryShape,
    from: (f32, f32),
    to: (f32, f32),
    even: bool,
) -> (Rect, (bool, bool)) {
    let (mut dx, mut dy) = (to.0 - from.0, to.1 - from.1);
    let line = zcel_io::shapes::is_line(shape.preset);
    if even {
        let side = dx.abs().max(dy.abs());
        let (wide, high) = (dx.abs(), dy.abs());
        if line && high < wide * 0.4 {
            dy = 0.;
        } else if line && wide < high * 0.4 {
            dx = 0.;
        } else {
            (dx, dy) = (side.copysign(dx), side.copysign(dy));
        }
    }
    let rect = Rect {
        x: from.0.min(from.0 + dx).max(0.),
        y: from.1.min(from.1 + dy).max(0.),
        w: dx.abs(),
        h: dy.abs(),
    };
    // Only a line has a way it was drawn.
    (rect, (line && dx < 0., line && dy < 0.))
}

/// The box of a shape before it is turned, in the box it takes on the
/// sheet: one on its side is as wide as that is high.
fn own_box(rect: Rect, place: &Place) -> Rect {
    if place.is_sideways() {
        tipped(rect)
    } else {
        rect
    }
}

/// `rect` turned a quarter about its middle.
fn tipped(rect: Rect) -> Rect {
    Rect {
        x: rect.x + (rect.w - rect.h) / 2.,
        y: rect.y + (rect.h - rect.w) / 2.,
        w: rect.h,
        h: rect.w,
    }
}

fn turned_by((x, y): (f32, f32), degrees: f64) -> (f32, f32) {
    let (x, y) = Affine::rotate(degrees).apply((f64::from(x), f64::from(y)));
    (x as f32, y as f32)
}

/// `rect`, the box on the sheet of a shape at `place`, with a handle of the
/// shape pulled by `delta`: the side or the corner across from it stays
/// where it is, however the shape is turned.
pub(super) fn pull_turned(
    handle: Handle,
    rect: Rect,
    place: &Place,
    delta: (f32, f32),
    keep: bool,
    least: f32,
) -> Rect {
    let own = own_box(rect, place);
    let new = handle.pull(own, turned_by(delta, -place.turn), keep, least);
    let middle = |r: Rect| (r.x + r.w / 2., r.y + r.h / 2.);
    let (was, now) = (middle(own), middle(new));
    let moved = turned_by((now.0 - was.0, now.1 - was.1), place.turn);
    let rect = Rect {
        x: was.0 + moved.0 - new.w / 2.,
        y: was.1 + moved.1 - new.h / 2.,
        ..new
    };
    own_box(rect, place)
}

/// What is drawn of a shape or a picture.
pub(super) fn object_of(drawing: &Drawing) -> Option<&Object> {
    drawing.kind.object().map(|o| &**o)
}

/// A place of a shape's own plane, from its middle, as the shape is
/// flipped and turned.
pub(super) fn placed(place: &Place, (x, y): (f32, f32)) -> (f32, f32) {
    let x = if place.flip_h { -x } else { x };
    let y = if place.flip_v { -y } else { y };
    turned_by((x, y), place.turn)
}

fn unplaced(place: &Place, at: (f32, f32)) -> (f32, f32) {
    let (x, y) = turned_by(at, -place.turn);
    (
        if place.flip_h { -x } else { x },
        if place.flip_v { -y } else { y },
    )
}

/// The galleries that stand in for the lists of the ribbon's controls.
pub(super) fn gallery_of(control: &str) -> Option<Box<dyn Action>> {
    match control {
        "insert.illustrations.shapes" => Some(Box::new(ShapesGallery)),
        "shape_format.shape_styles.shape_fill" | "chart_format.shape_styles.shape_fill" => {
            Some(Box::new(ShapeFillGallery))
        }
        "shape_format.wordart_styles.text_fill" => Some(Box::new(ShapeTextGallery)),
        "shape_format.wordart_styles.text_outline" => Some(Box::new(TextOutlineGallery)),
        _ => None,
    }
}

/// Inches as the Size boxes show them.
pub fn inches(pixels: f32) -> String {
    format!("{}\"", (f64::from(pixels) / 96. * 100.).round() / 100.)
}

/// A length typed in a Size box, in pixels at 100%: inches, or with their
/// names centimetres, millimetres, points or pixels.
pub(super) fn typed_length(typed: &str) -> Option<f32> {
    let typed = typed.trim().to_lowercase().replace(',', ".");
    let number = typed.trim_end_matches(|c: char| c.is_alphabetic() || c == '"' || c == ' ');
    let unit = match typed[number.len()..].trim() {
        "" | "\"" | "in" => 96.,
        "cm" => 96. / 2.54,
        "mm" => 96. / 25.4,
        "pt" => 96. / 72.,
        "px" => 1.,
        _ => return None,
    };
    let pixels = number.parse::<f32>().ok()? * unit;
    // Excel takes up to 169 inches.
    (0. ..=169. * 96.).contains(&pixels).then_some(pixels)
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
    /// What the grid's keys do while a shape is selected or waited for;
    /// before the grid's own handlers, which have them else.
    pub(super) fn shape_keys(root: Div, cx: &mut Context<Self>) -> Div {
        on!(root, cx, {
            Confirm => |t, _, _, cx| {
                if !t.picture_key(cx) && !t.drawing_key(true, cx) {
                    cx.propagate();
                }
            },
            Cancel => |t, _, _, cx| {
                if t.menu_open() || !(t.picture_key(cx)
                    || t.drawing_key(false, cx)
                    || t.leave_select_objects(cx)) {
                    cx.propagate();
                }
            },
            MoveUp => |t, _, _, cx| if !t.crop_by_key((0., -1.), false, cx) { cx.propagate() },
            MoveDown => |t, _, _, cx| if !t.crop_by_key((0., 1.), false, cx) { cx.propagate() },
            MoveLeft => |t, _, _, cx| if !t.crop_by_key((-1., 0.), false, cx) { cx.propagate() },
            MoveRight => |t, _, _, cx| if !t.crop_by_key((1., 0.), false, cx) { cx.propagate() },
            SelectUp => |t, _, _, cx| t.size_by_key(false, true, cx),
            SelectDown => |t, _, _, cx| t.size_by_key(false, false, cx),
            SelectRight => |t, _, _, cx| t.size_by_key(true, true, cx),
            SelectLeft => |t, _, _, cx| t.size_by_key(true, false, cx),
            WordLeft => |t, _, _, cx| if !t.turn_by_key(false, cx) { cx.propagate() },
            WordRight => |t, _, _, cx| if !t.turn_by_key(true, cx) { cx.propagate() },
            EditCell => |t, _, w, cx| match t.state.selected_drawing().map(|d| d.id) {
                Some(id) if t.state.takes_text(id) => {
                    t.type_in_shape(id, None, w, cx);
                }
                Some(id) if t.edit_smartart(id, w, cx) => {}
                _ => cx.propagate(),
            },
        })
    }

    pub(super) fn shape_actions(root: Div, cx: &mut Context<Self>) -> Div {
        on!(root, cx, {
            ShapesGallery => |t, _, w, cx| t.open_shapes(Popup::Shapes { change: false }, w, cx),
            ChangeShapeGallery => |t, _, w, cx| t.open_shapes(Popup::Shapes { change: true }, w, cx),
            ShapeStylesGallery => |t, _, w, cx| t.open_shapes(Popup::Styles, w, cx),
            ShapeFillGallery => |t, _, w, cx| t.open_shapes(Popup::Paint(Paint::Fill), w, cx),
            ShapeOutlineGallery => |t, _, w, cx| t.open_shapes(Popup::Paint(Paint::Line), w, cx),
            ShapeTextGallery => |t, _, w, cx| t.open_shapes(Popup::Paint(Paint::Text), w, cx),
            TextOutlineGallery => |t, _, w, cx| t.open_shapes(Popup::Paint(Paint::TextLine), w, cx),
            ApplyTextOutline => |t, _, _, cx| {
                let line = Fill::Solid(t.shape_tools.text_line.clone());
                t.edit_shapes(vec![ShapeEdit::Letters(LetterEdit::Line(line))], cx);
            },
            ApplyShapeText => |t, _, _, cx| {
                let color = t.shape_tools.text.clone();
                t.edit_shapes(vec![ShapeEdit::Letters(LetterEdit::Color(Some(color)))], cx);
            },
            ApplyShapeFill => |t, _, _, cx| {
                let color = t.shape_tools.fill.clone();
                t.edit_shapes(vec![ShapeEdit::Fill(Some(color))], cx);
            },
            ApplyShapeOutline => |t, _, _, cx| {
                let color = t.shape_tools.line.clone();
                t.edit_shapes(vec![ShapeEdit::Line(Some(color))], cx);
            },
            SetShapeLine => |t, a, _, cx| t.edit_shapes(vec![match a.line {
                ShapeLine::Width(quarters) => ShapeEdit::LineWidth(f64::from(quarters) / 4.),
                ShapeLine::Dash(dash) => ShapeEdit::LineDash(dash),
                ShapeLine::Heads(start, end) => ShapeEdit::Heads(start, end),
            }], cx),
            DrawTextBox => |t, _, w, cx| t.draw_shape(TEXT_BOX, w, cx),
            EditShapeText => |t, _, w, cx| {
                if let Some(id) = t.state.selected_drawing().map(|d| d.id) {
                    t.type_in_shape(id, None, w, cx);
                }
            },
            BringForward => |t, _, _, cx| t.update(cx, |s| { s.step_drawings(true); }),
            SendBackward => |t, _, _, cx| t.update(cx, |s| { s.step_drawings(false); }),
            GroupDrawings => |t, _, _, cx| t.group_drawings(cx),
            RegroupDrawings => |t, _, _, cx| t.regroup_drawings(cx),
            ToggleSnapToGrid => |t, _, _, cx| t.toggle_snap(|s| &mut s.grid, cx),
            ToggleSnapToShape => |t, _, _, cx| t.toggle_snap(|s| &mut s.shapes, cx),
            UngroupDrawings => |t, _, _, cx| t.update(cx, |s| { s.ungroup_drawings(); }),
            FlipShapeVertical => |t, _, _, cx| t.update(cx, |s| { s.flip_shapes(true); }),
            FlipShapeHorizontal => |t, _, _, cx| t.update(cx, |s| { s.flip_shapes(false); }),
            AlignDrawings => |t, a, _, cx| {
                let way = a.way;
                t.update(cx, |s| { s.align_drawings(way); });
            },
            TypeShapeHeight => |t, _, w, cx| t.type_shape_size(true, w, cx),
            TypeShapeWidth => |t, _, w, cx| t.type_shape_size(false, w, cx),
            TurnShapes => |t, a, _, cx| {
                let degrees = f64::from(a.degrees);
                t.update(cx, |s| { s.turn_shapes(degrees); });
            },
        })
    }

    fn edit_shapes(&mut self, edits: Vec<ShapeEdit>, cx: &mut Context<Self>) {
        self.update(cx, |s| {
            s.edit_shapes(&edits);
        });
    }

    /// Turns a snap on or off, in this window and those opened next.
    fn toggle_snap(&mut self, of: fn(&mut Snaps) -> &mut bool, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        *of(&mut self.snaps) ^= true;
        cx.set_global(SharedSnaps(self.snaps));
        cx.notify();
    }

    /// What a drag snaps to: with Alt held the lines between cells, on or
    /// not, as in Excel.
    pub(super) fn snaps_with(&self, alt: bool) -> Snaps {
        Snaps {
            grid: self.snaps.grid || alt,
            ..self.snaps
        }
    }

    fn regroup_drawings(&mut self, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.can_regroup() {
            return;
        }
        let package = self.package();
        self.update(cx, |s| {
            s.regroup_drawings(package.as_ref().map(|p| p.as_slice()));
        });
    }

    fn group_drawings(&mut self, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.can_group() {
            return;
        }
        let package = self.package();
        let mut grouped = true;
        self.update(cx, |s| {
            grouped = s.group_drawings(package.as_ref().map(|p| p.as_slice()));
        });
        if !grouped && self.notice.is_none() {
            self.notice = Some(Notice::error(super::copy_drawings::NOT_COPIED));
            cx.notify();
        }
    }

    /// Whether a shape is selected.
    pub(super) fn on_shape(&self) -> bool {
        self.state
            .selected_drawing()
            .is_some_and(|d| object_of(d).is_some())
    }

    /// Turns the selected shapes by a step to a side, as Alt with an arrow
    /// does. Says whether a shape is selected.
    pub(super) fn turn_by_key(&mut self, right: bool, cx: &mut Context<Self>) -> bool {
        let shape = self.state.editor().is_none() && self.on_shape();
        if shape {
            let by = if right { TURN_STEP } else { -TURN_STEP };
            self.update(cx, |s| {
                s.turn_shapes(by);
            });
        }
        shape
    }

    /// Makes the selected shapes a tenth wider or higher (or as much less),
    /// as Shift with an arrow does; else the key is the cells'.
    fn size_by_key(&mut self, wide: bool, grow: bool, cx: &mut Context<Self>) {
        // Of a picture being cropped they move the right and the lower side.
        let way = match (wide, grow) {
            (true, true) => (1., 0.),
            (true, false) => (-1., 0.),
            (false, true) => (0., -1.),
            (false, false) => (0., 1.),
        };
        if self.crop_by_key(way, true, cx) {
            return;
        }
        let size = self.state.object_size().filter(|_| self.on_shape());
        let Some((w, h)) = size.filter(|_| self.state.editor().is_none()) else {
            cx.propagate();
            return;
        };
        let by = if grow { KEY_STEP } else { 1. / KEY_STEP };
        self.update(cx, |s| {
            s.size_drawings(wide.then_some(w * by), (!wide).then_some(h * by));
        });
    }

    fn open_shapes(&mut self, popup: Popup, window: &mut Window, cx: &mut Context<Self>) {
        self.shape_tools.popup = None;
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let new = matches!(popup, Popup::Shapes { change: false });
        if !new && self.state.selected_drawing().is_none() {
            return;
        }
        self.shape_tools.popup = Some(popup);
        self.shape_tools.scroll = ScrollHandle::new();
        self.dialog_keys.enter_field();
        window.focus(&self.shape_tools.focus, cx);
        cx.notify();
    }

    fn close_shapes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shape_tools.popup = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The next drag on the sheet draws `shape`; Enter puts one at the
    /// active cell, and Escape goes back.
    pub(super) fn draw_shape(
        &mut self,
        shape: GalleryShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() || !self.state.may_add_drawing() {
            self.apply(cx, |_| {});
            return;
        }
        self.shape_tools.draws = Some(shape);
        self.notice = Some(Notice::info(format!(
            "Drag on the sheet to draw: {}. Enter puts it at the active cell, Escape cancels.",
            shape.label
        )));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Stops waiting for a shape to be drawn. Says which one it was.
    fn stop_drawing(&mut self) -> Option<GalleryShape> {
        let shape = self.shape_tools.draws.take()?;
        self.notice = None;
        Some(shape)
    }

    /// Enter or Escape while a shape is waited for. Says whether one was.
    pub(super) fn drawing_key(&mut self, make: bool, cx: &mut Context<Self>) -> bool {
        let Some(shape) = self.stop_drawing() else {
            return false;
        };
        self.drag = Drag::None;
        if make {
            let active = self.state.active();
            let at = (
                self.state.col_span(0, active.col),
                self.state.row_span(0, active.row),
            );
            self.make_shape(shape, at, at, false, cx);
        }
        cx.notify();
        true
    }

    /// Where a place in the window is in the cell area of its pane.
    pub(super) fn in_cells(&self, position: Point<Pixels>) -> (f32, f32) {
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        (
            f32::from(position.x) - dx - self.grid_left() - header_w,
            f32::from(position.y) - dy - self.grid_top() - header_h,
        )
    }

    /// Where a place in the window is on the sheet.
    pub(super) fn on_sheet(&self, position: Point<Pixels>) -> (f32, f32) {
        let (x, y) = self.in_cells(position);
        // Counted the way the sheet runs.
        let x = self.state.sheet_x(x);
        let (sx, sy) = self.state.scrolled();
        let x = if x < self.state.frozen_width() {
            x
        } else {
            x + sx
        };
        let y = if y < self.state.frozen_height() {
            y
        } else {
            y + sy
        };
        (x.max(0.), y.max(0.))
    }

    /// A press on the sheet while a shape is waited for begins it. Says
    /// whether one was.
    pub(super) fn begin_shape(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(shape) = self.shape_tools.draws else {
            return false;
        };
        let snaps = self.snaps_with(event.modifiers.alt);
        let from = self.on_sheet(event.position);
        let from = self.state.snapped_point(from, snaps);
        self.drag = Drag::NewShape {
            shape,
            from,
            to: from,
            even: event.modifiers.shift,
        };
        cx.notify();
        true
    }

    /// Follows the pointer with what is dragged of a shape. Says whether
    /// something is.
    pub(super) fn drag_shape(
        &mut self,
        position: Point<Pixels>,
        (shift, alt): (bool, bool),
        cx: &mut Context<Self>,
    ) -> bool {
        match self.drag {
            Drag::NewShape { shape, from, .. } => {
                let to = self.on_sheet(position);
                let to = self.state.snapped_point(to, self.snaps_with(alt));
                self.drag = Drag::NewShape {
                    shape,
                    from,
                    to,
                    even: shift,
                };
            }
            Drag::ShapeText => self.point_shape_text(position, 1, true, cx),
            Drag::Turn { id, from } => self.drag_turn(id, from, position, shift),
            Drag::Grip { id, index } => self.drag_grip(id, index, position),
            Drag::Crop(grab) => self.drag_crop(grab, position, shift),
            _ => return self.drag_objects(position, cx),
        }
        cx.notify();
        true
    }

    /// The shape `id` with its box in the cell area, as the book has it.
    fn shape_on_screen(&self, id: DrawingId) -> Option<(&Drawing, Place, Rect)> {
        let drawing = self.state.book.drawing(self.state.sheet(), id)?;
        let place = object_of(drawing)?.place;
        Some((drawing, place, self.state.drawing_rect(&drawing.anchor)))
    }

    fn preview(&mut self, id: DrawingId, edit: ShapeEdit) {
        if let Some(new) = self.state.shape_with(id, std::slice::from_ref(&edit)) {
            self.shape_tools.preview = Some((new, edit));
            self.shape_tools.looks += 1;
        }
    }

    /// Turns the shape so that the handle over it, taken hold of at `from`
    /// degrees, points at the pointer.
    fn drag_turn(&mut self, id: DrawingId, from: f64, position: Point<Pixels>, even: bool) {
        let to = self.angle_at(id, position);
        let Some((to, turn)) = to.zip(self.shape_on_screen(id).map(|(_, p, _)| p.turn)) else {
            return;
        };
        let mut turn = turn + to - from;
        if even {
            turn = (turn / TURN_STEP).round() * TURN_STEP;
        }
        self.preview(id, ShapeEdit::Turn(turn.round().rem_euclid(360.)));
    }

    /// The degrees from the middle of a shape to the pointer.
    fn angle_at(&self, id: DrawingId, position: Point<Pixels>) -> Option<f64> {
        let (_, _, rect) = self.shape_on_screen(id)?;
        let (x, y) = self.in_cells(position);
        let (dx, dy) = (x - rect.x - rect.w / 2., y - rect.y - rect.h / 2.);
        Some(f64::from(dy).atan2(f64::from(dx)).to_degrees())
    }

    fn drag_grip(&mut self, id: DrawingId, index: usize, position: Point<Pixels>) {
        let (x, y) = self.in_cells(position);
        let zoom = self.state.zoom();
        let Some((drawing, place, rect)) = self.shape_on_screen(id) else {
            return;
        };
        let own = own_box(rect, &place);
        let at = (x - rect.x - rect.w / 2., y - rect.y - rect.h / 2.);
        let (x, y) = unplaced(&place, at);
        let to = (x + own.w / 2., y + own.h / 2.);
        let real = |v: f32| f64::from(v / zoom);
        let adjusts = geometry_of(drawing)
            .and_then(|g| g.pull((real(own.w), real(own.h)), index, (real(to.0), real(to.1))));
        if let Some(adjusts) = adjusts {
            self.preview(id, ShapeEdit::Adjust(adjusts));
        }
    }

    /// Ends what is dragged of a shape.
    pub(super) fn drop_shape(&mut self, drag: Drag, cx: &mut Context<Self>) {
        match drag {
            Drag::NewShape {
                shape,
                from,
                to,
                even,
            } => {
                self.stop_drawing();
                self.make_shape(shape, from, to, even, cx);
            }
            Drag::Turn { id, .. } | Drag::Grip { id, .. } => {
                let Some((_, edit)) = self.shape_tools.preview.take() else {
                    return;
                };
                let turn = self.shape_on_screen(id).map(|(_, place, _)| place.turn);
                self.update(cx, |s| match edit {
                    // All that are selected turn as this one did.
                    ShapeEdit::Turn(to) => {
                        s.turn_shapes(to - turn.unwrap_or(0.));
                    }
                    edit => {
                        s.edit_shapes(&[edit]);
                    }
                });
            }
            _ => {}
        }
        cx.notify();
    }

    /// A shape drawn from one place of the sheet to another is made; one
    /// drawn by a click has Excel's size.
    fn make_shape(
        &mut self,
        shape: GalleryShape,
        from: (f32, f32),
        to: (f32, f32),
        even: bool,
        cx: &mut Context<Self>,
    ) {
        let (mut rect, mut flips) = drawn_rect(shape, from, to, even);
        if rect.w < CLICK && rect.h < CLICK {
            let side = SHAPE_SIDE * self.state.zoom();
            flips = (false, false);
            rect = Rect {
                x: from.0,
                y: from.1,
                w: side,
                h: side,
            };
        }
        self.update(cx, |s| {
            s.insert_shape(shape, rect, flips);
        });
        // A text box is there to be typed in.
        if shape.text_box {
            self.type_in_new_shape();
        }
    }

    /// The shape just made takes what is typed next.
    pub(super) fn type_in_new_shape(&mut self) {
        self.shape_tools.starts = self.state.selected_drawing().map(|d| d.id);
    }

    /// The shape being drawn, over the cells.
    pub(super) fn new_shape_layer(&self) -> Option<Div> {
        let Drag::NewShape {
            shape,
            from,
            to,
            even,
        } = self.drag
        else {
            return None;
        };
        let (rect, flips) = drawn_rect(shape, from, to, even);
        let (sx, sy) = self.state.scrolled();
        let (fw, fh) = (self.state.frozen_width(), self.state.frozen_height());
        let paint = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                for path in outline_path(shape, (rect.w, rect.h), flips, bounds.origin) {
                    window.paint_path(path, colors::grid_selection());
                }
            },
        );
        Some(
            div()
                .absolute()
                .left(px(rect.x - if from.0 < fw { 0. } else { sx }))
                .top(px(rect.y - if from.1 < fh { 0. } else { sy }))
                .w(px(rect.w.max(1.)))
                .h(px(rect.h.max(1.)))
                .child(paint.size_full()),
        )
    }

    /// A press on a drawing: selects it, or with `add` adds it to those
    /// selected or takes it from them once it is let go where it was. One
    /// of several selected keeps them all, for a drag.
    pub(super) fn press_drawing(
        &mut self,
        id: DrawingId,
        on_handle: bool,
        add: bool,
        cx: &mut Context<Self>,
    ) {
        self.shape_tools.pressed = None;
        if on_handle {
            return;
        }
        let selected = self.state.selected_drawings();
        let there = selected.contains(&id);
        self.shape_tools.pressed = (there && (add || selected.len() > 1)).then_some((id, add));
        if there {
            return;
        }
        self.update(cx, |s| {
            if add {
                s.toggle_drawing(id);
            } else {
                s.select_drawing(Some(id));
            }
        });
    }

    /// A drawing pressed is let go where it was.
    pub(super) fn released_drawing(&mut self, cx: &mut Context<Self>) {
        if let Some((id, add)) = self.shape_tools.pressed.take() {
            self.update(cx, |s| {
                if add {
                    s.toggle_drawing(id);
                } else {
                    s.select_drawing(Some(id));
                }
            });
        }
        cx.notify();
    }

    /// The handles of a selected shape: its frame, the eight that size it,
    /// the one that turns it and those that change its form, all turned as
    /// it is.
    pub(super) fn shape_handles(
        &self,
        drawing: &Drawing,
        rect: Rect,
        alone: bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let shown = self.shape_tools.previewed(drawing.id).map(|(d, _)| d);
        let drawing = shown.unwrap_or(drawing);
        let Some(place) = object_of(drawing).map(|o| o.place) else {
            return Vec::new();
        };
        let (id, zoom) = (drawing.id, self.state.zoom());
        let own = own_box(rect, &place);
        let middle = (rect.w / 2., rect.h / 2.);
        let at = move |(x, y): (f32, f32)| {
            let (x, y) = turned_by((x, y), place.turn);
            (x + middle.0, y + middle.1)
        };
        let half = (own.w / 2., own.h / 2.);
        let line = geometry_of(drawing).is_some_and(
            |g| matches!(g, Geometry::Preset { name, .. } if zcel_io::shapes::is_line(name)),
        );
        let over = (0., -half.1 - TURN_UP);
        let corners = [
            at((-half.0, -half.1)),
            at((half.0, -half.1)),
            at((half.0, half.1)),
            at((-half.0, half.1)),
        ];
        let stem = [at((0., -half.1)), at(over)];
        let frame = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let at = |(x, y): (f32, f32)| bounds.origin + point(px(x), px(y));
                let mut path = gpui::PathBuilder::stroke(px(1.));
                if !line {
                    path.move_to(at(corners[0]));
                    corners[1..].iter().for_each(|p| path.line_to(at(*p)));
                    path.close();
                    if alone {
                        path.move_to(at(stem[0]));
                        path.line_to(at(stem[1]));
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, colors::grid_selection());
                }
            },
        );
        let mut out = vec![frame.absolute().inset_0().into_any_element()];
        let mark = |(x, y): (f32, f32), side: f32| {
            div()
                .absolute()
                .left(px(x - side / 2.))
                .top(px(y - side / 2.))
                .size(px(side))
                .border_1()
                .border_color(colors::grid_selection())
                .occlude()
                .on_mouse_move(cx.listener(Self::on_mouse_move))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                        let keys = (event.modifiers.control, event.modifiers.alt);
                        this.end_drag(keys, cx);
                    }),
                )
        };
        for handle in Handle::ALL {
            let to = (f32::from(handle.dx), f32::from(handle.dy));
            // A line has a handle at each of its ends.
            let (flat, on_line) = (own.w < 1. || own.h < 1., to.0 != 0. && to.1 != 0.);
            let end = (to.0 == to.1) == (place.flip_h == place.flip_v);
            if line && !(on_line && (end || flat)) {
                continue;
            }
            let el = mark(at((to.0 * half.0, to.1 * half.1)), super::drawings::HANDLE)
                .bg(colors::cell_bg())
                .cursor(turned_cursor(handle, place.turn))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.drawing_mouse_down(id, Some(handle), event, window, cx);
                    }),
                );
            out.push(el.into_any_element());
        }
        if !alone || !self.may_change_shape() {
            return out;
        }
        if !line {
            let el = mark(at(over), GRIP)
                .rounded_full()
                .bg(colors::cell_bg())
                .cursor(gpui::CursorStyle::ClosedHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        if let Some(from) = this.angle_at(id, event.position) {
                            this.drag = Drag::Turn { id, from };
                        }
                    }),
                );
            out.push(el.into_any_element());
        }
        let real = |v: f32| f64::from(v / zoom);
        let grips = geometry_of(drawing).map(|g| g.grips(real(own.w), real(own.h)));
        for (index, (x, y)) in grips.unwrap_or_default().into_iter().enumerate() {
            let (x, y) = (x as f32 * zoom - half.0, y as f32 * zoom - half.1);
            let (x, y) = placed(&place, (x, y));
            let el = mark((x + middle.0, y + middle.1), GRIP)
                .rounded_full()
                .bg(colors::shape_grip())
                .cursor(gpui::CursorStyle::PointingHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        this.drag = Drag::Grip { id, index };
                    }),
                );
            out.push(el.into_any_element());
        }
        out
    }

    /// Whether protection leaves the shapes of the sheet to be changed.
    fn may_change_shape(&self) -> bool {
        self.state.sheet_protection().is_none_or(|p| p.edit_objects)
    }

    /// The box a shape is shown in while it is turned, which tips over with
    /// it.
    pub(super) fn turning_rect(&self, drawing: &Drawing) -> Option<Rect> {
        let (new, _) = self.shape_tools.previewed(drawing.id)?;
        let (was, now) = (object_of(drawing)?.place, object_of(new)?.place);
        let rect = self.state.drawing_rect(&drawing.anchor);
        Some(if was.is_sideways() == now.is_sideways() {
            rect
        } else {
            tipped(rect)
        })
    }

    pub(super) fn render_shape_tools(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let popup = self.shape_tools.popup.as_ref()?;
        let scroll = self.shape_tools.scroll.clone();
        let (title, width, body, extra) = match popup {
            Popup::Shapes { change } => {
                let change = *change;
                let width = SHAPE_COLUMNS as f32 * (SHAPE_CELL + CELL_EXTRA) - 4.;
                let body = dialog::scrolled(&scroll, || shape_groups(change, width, cx));
                (
                    if change { "Change Shape" } else { "Shapes" },
                    width,
                    body,
                    None,
                )
            }
            Popup::Styles => {
                let width = STYLE_COLUMNS as f32 * (STYLE_CELL.0 + CELL_EXTRA) - 4.;
                let body = dialog::scrolled(&scroll, || vec![self.style_cells(width, cx)]);
                ("Shape Styles", width, body, None)
            }
            Popup::Paint(paint) => {
                let paint = *paint;
                let width = 10. * (super::controls::SWATCH + super::controls::SWATCH_GAP);
                let (title, none) = match paint {
                    Paint::Fill => ("Shape Fill", "&No Fill"),
                    Paint::Line => ("Shape Outline", "&No Outline"),
                    // The colour of the shape's style, as Font Color's.
                    Paint::Text => ("Text Fill", "&Automatic"),
                    Paint::TextLine => ("Text Outline", "&No Outline"),
                };
                let body = dialog::scrolled(&scroll, || self.color_cells(paint, cx));
                let none = dialog::button(none, cx, move |this, window, cx| {
                    this.pick_shape_color(paint, None, window, cx);
                });
                let more = dialog::button("&More Colors\u{2026}", cx, move |this, window, cx| {
                    let done = move |this: &mut Self,
                                     color: Color,
                                     window: &mut Window,
                                     cx: &mut Context<Self>| {
                        let color = ShapeColor::rgb(color.to_rgb());
                        this.pick_shape_color(paint, Some(color), window, cx);
                    };
                    this.open_more_colors(None, done, window, cx);
                });
                (
                    title,
                    width.max(230.),
                    body,
                    Some(div().flex().gap_2().child(none).child(more)),
                )
            }
        };
        let list = div()
            .id("shape-gallery")
            .max_h(px(LIST_H))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .children(body);
        let close = dialog::default_button("Close", cx, Self::close_shapes);
        let foot = div()
            .mt_3()
            .flex()
            .flex_none()
            .justify_between()
            .gap_2()
            .child(div().children(extra))
            .child(close);
        let top = self.bar_height() + 24.;
        let panel = dialog::panel(title, width + 40., top, window, cx)
            .child(list)
            .child(foot);
        if self.more_colors.is_open() {
            return Some(panel);
        }
        Some(
            panel
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.shape_tools.focus)
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_shapes(window, cx);
                })),
        )
    }

    fn pick_shape(
        &mut self,
        shape: GalleryShape,
        change: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_shapes(window, cx);
        if change {
            self.edit_shapes(vec![ShapeEdit::Geometry(shape.preset.to_owned())], cx);
        } else {
            self.draw_shape(shape, window, cx);
        }
    }

    fn pick_shape_color(
        &mut self,
        paint: Paint,
        color: Option<ShapeColor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_shapes(window, cx);
        if let Some(color) = &color {
            let last = match paint {
                Paint::Fill => &mut self.shape_tools.fill,
                Paint::Line => &mut self.shape_tools.line,
                Paint::Text => &mut self.shape_tools.text,
                Paint::TextLine => &mut self.shape_tools.text_line,
            };
            *last = color.clone();
        }
        let edit = match paint {
            Paint::Fill => ShapeEdit::Fill(color),
            Paint::Line => ShapeEdit::Line(color),
            Paint::Text => ShapeEdit::Letters(LetterEdit::Color(color)),
            Paint::TextLine => {
                ShapeEdit::Letters(LetterEdit::Line(color.map_or(Fill::None, Fill::Solid)))
            }
        };
        self.edit_shapes(vec![edit], cx);
    }

    /// The colour a press of Shape Fill, Shape Outline or Text Fill gives.
    pub(super) fn last_shape_color(&self, paint: Paint) -> Color {
        let tools = &self.shape_tools;
        let color = match paint {
            Paint::Fill => &tools.fill,
            Paint::Line => &tools.line,
            Paint::Text => &tools.text,
            Paint::TextLine => &tools.text_line,
        };
        let theme = self.state.book.theme().colors.colors;
        let black = zcel_core::shape::color::Rgba::BLACK;
        Color::rgb(color.resolve(&theme, black).rgb)
    }

    /// What a colour of the theme shows as in this book.
    pub(super) fn shown_color(&self, color: &ShapeColor) -> gpui::Rgba {
        let colors = self.state.book.theme().colors.colors;
        let c = color.resolve(&colors, zcel_core::shape::color::Rgba::BLACK);
        gpui::rgb(c.rgb)
    }

    fn color_cells(&self, paint: Paint, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let theme = theme_palette();
        let standard = STANDARD
            .iter()
            .map(|(name, rgb)| ((*name).to_owned(), ShapeColor::rgb(*rgb)))
            .collect();
        [("Theme Colors", theme), ("Standard Colors", standard)]
            .into_iter()
            .map(|(label, all): (&str, Vec<(String, ShapeColor)>)| {
                let grid = widgets::swatches(label, 10, || {
                    all.into_iter()
                        .map(|(name, color)| {
                            let shown = self.shown_color(&color);
                            widgets::swatch(name, Some(shown), false, 10, cx, move |t, w, cx| {
                                t.pick_shape_color(paint, Some(color.clone()), w, cx);
                            })
                        })
                        .collect()
                });
                div()
                    .id(SharedString::from(label))
                    .flex_none()
                    .pb_1()
                    .child(dialog::section(match label {
                        "Theme Colors" => "Theme Colors",
                        _ => "Standard Colors",
                    }))
                    .child(grid)
            })
            .collect()
    }

    fn style_cells(&self, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let cells = || {
            quick_styles()
                .into_iter()
                .map(|(name, style)| {
                    // The theme's second fill is a light one of the colour.
                    let mut fill = style.fill.1.clone();
                    if style.fill.0 == 2 {
                        fill.changes.push(ColorChange::Tint(0.5));
                    }
                    let fill = self.shown_color(&fill);
                    let line = self.shown_color(&style.line.1);
                    let picture = div()
                        .w(px(STYLE_CELL.0))
                        .h(px(STYLE_CELL.1))
                        .flex()
                        .items_center()
                        .justify_center()
                        .radius_medium()
                        .bg(fill)
                        .when(style.line.0 > 0, |d| d.border_1().border_color(line))
                        .when(style.effect > 1, |d| d.elevation(tokens::SHADOW4))
                        .text_color(self.shown_color(&style.text))
                        .child("Abc");
                    widgets::gallery_cell(
                        name,
                        false,
                        STYLE_COLUMNS,
                        picture,
                        cx,
                        move |t, w, cx| {
                            t.close_shapes(w, cx);
                            t.edit_shapes(vec![ShapeEdit::Style(style.clone())], cx);
                        },
                    )
                    .into_any_element()
                })
                .collect()
        };
        widgets::gallery("Theme Styles", cells)
            .flex_none()
            .w(px(width))
    }
}

/// The groups of the Shapes gallery. Excel's Change Shape has no lines.
fn shape_groups(change: bool, width: f32, cx: &mut Context<Workbook>) -> Vec<Stateful<Div>> {
    GALLERY
        .iter()
        .filter(|(label, _)| !change || *label != "Lines")
        .map(|(label, shapes)| {
            let cells = shapes
                .iter()
                .filter(|s| !change || !s.text_box)
                .map(|shape| {
                    let shape = *shape;
                    let icon = shape_icon(shape);
                    widgets::gallery_cell(shape.label, false, SHAPE_COLUMNS, icon, cx, {
                        move |this, window, cx| this.pick_shape(shape, change, window, cx)
                    })
                    .into_any_element()
                })
                .collect::<Vec<_>>();
            div()
                .id(*label)
                .flex_none()
                .child(dialog::section(label))
                .child(widgets::gallery(*label, || cells).w(px(width)))
        })
        .collect()
}

fn geometry_of(drawing: &Drawing) -> Option<&Geometry> {
    match &object_of(drawing)?.kind {
        zcel_core::shape::ObjectKind::Shape(shape) => Some(&shape.geometry),
        _ => None,
    }
}

/// The pointer over a handle of a shape turned so far: along the way it
/// pulls on screen.
pub(super) fn turned_cursor(handle: Handle, turn: f64) -> gpui::CursorStyle {
    let way = turned_by((f32::from(handle.dx), f32::from(handle.dy)), turn);
    let step = |v: f32| if v.abs() < 0.4 { 0 } else { v.signum() as i8 };
    super::drawings::resize_cursor(Handle {
        dx: step(way.0),
        dy: step(way.1),
    })
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
    use zcel_core::Book;
    use zcel_core::shape::gallery::by_label;

    use super::*;
    use crate::workbook::key_bindings;

    fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        // What is drawn is found by its marks only once the fonts are read.
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// A place of the cell area in the window.
    fn at(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, x: f32, y: f32) -> Point<Pixels> {
        wb.read_with(vcx, |wb, _| {
            let (w, h) = wb.header_size();
            point(px(wb.grid_left() + w + x), px(wb.grid_top() + h + y))
        })
    }

    fn drag(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        from: (f32, f32),
        to: (f32, f32),
        keys: Modifiers,
    ) {
        let from = at(wb, vcx, from.0, from.1);
        let to = at(wb, vcx, to.0, to.1);
        vcx.simulate_mouse_down(from, MouseButton::Left, keys);
        vcx.simulate_mouse_move(to, MouseButton::Left, keys);
        vcx.simulate_mouse_up(to, MouseButton::Left, keys);
        vcx.run_until_parked();
    }

    fn draw(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, label: &str) {
        wb.update_in(vcx, |wb, window, cx| {
            wb.draw_shape(by_label(label).unwrap(), window, cx);
        });
        vcx.run_until_parked();
    }

    fn selected(wb: &Workbook) -> (Drawing, Rect) {
        let drawing = wb.state.selected_drawing().unwrap().clone();
        let rect = wb.state.anchor_rect(&drawing.anchor);
        (drawing, rect)
    }

    #[gpui::test]
    fn a_drag_draws_the_shape_chosen_in_one_step(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        vcx.dispatch_action(ShapesGallery);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.is_modal()));
        wb.update_in(vcx, |wb, window, cx| {
            wb.pick_shape(by_label("Oval").unwrap(), false, window, cx);
        });
        vcx.run_until_parked();
        drag(&wb, vcx, (200., 150.), (100., 90.), Modifiers::default());
        wb.read_with(vcx, |wb, _| {
            let (drawing, rect) = selected(wb);
            assert_eq!(drawing.name, "Oval 1");
            let near = |a: f32, b: f32| (a - b).abs() < 1.;
            assert!(near(rect.x, 100.) && near(rect.y, 90.), "{rect:?}");
            assert!(near(rect.w, 100.) && near(rect.h, 60.), "{rect:?}");
            // Its tab of the ribbon shows, and nothing more is drawn.
            assert!(wb.shape_tools.draws.is_none());
            let facts = wb.ribbon_facts_for_tests();
            assert!(facts.has(crate::ribbon::model::Context::Shape));
        });
        vcx.dispatch_action(crate::workbook::Undo);
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.drawings().count()), 0);
        // Escape stops it; Enter puts one at the active cell.
        draw(&wb, vcx, "Rectangle");
        vcx.simulate_keystrokes("escape");
        assert!(wb.read_with(vcx, |wb, _| wb.shape_tools.draws.is_none()));
        draw(&wb, vcx, "Rectangle");
        vcx.simulate_keystrokes("enter");
        let (_, rect) = wb.read_with(vcx, |wb, _| selected(wb));
        assert_eq!((rect.x, rect.w, rect.h), (0., SHAPE_SIDE, SHAPE_SIDE));
    }

    #[gpui::test]
    fn a_drag_snaps_to_the_grid_while_that_is_on_or_alt_is_held(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        draw(&wb, vcx, "Rectangle");
        drag(&wb, vcx, (110., 70.), (160., 100.), Modifiers::default());
        let (_, first) = wb.read_with(vcx, |wb, _| selected(wb));
        let (col, row) = wb.read_with(vcx, |wb, _| {
            (wb.state.col_span(0, 3), wb.state.row_span(0, 7))
        });
        let corner = |vcx: &mut VisualTestContext| {
            let (_, rect) = wb.read_with(vcx, |wb, _| selected(wb));
            (rect.x.round(), rect.y.round())
        };
        let from = (first.x + 20., first.y + 10.);
        // Let go a few pixels off the corner of D8.
        let to = (from.0 + col - first.x + 5., from.1 + row - first.y - 4.);
        let near = (col + 5., row - 4.);
        drag(&wb, vcx, from, to, Modifiers::default());
        assert_eq!(corner(vcx), (near.0.round(), near.1.round()));
        vcx.dispatch_action(crate::workbook::Undo);
        drag(&wb, vcx, from, to, Modifiers::alt());
        assert_eq!(corner(vcx), (col.round(), row.round()));
        vcx.dispatch_action(crate::workbook::Undo);
        vcx.dispatch_action(ToggleSnapToGrid);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.ribbon_facts_for_tests().snaps.grid));
        drag(&wb, vcx, from, to, Modifiers::default());
        assert_eq!(corner(vcx), (col.round(), row.round()));
        // A click moves nothing.
        let moved = wb.read_with(vcx, |wb, _| wb.state.revision());
        let on = (col + 20., row + 10.);
        drag(&wb, vcx, on, on, Modifiers::default());
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.revision()), moved);
        vcx.dispatch_action(ToggleSnapToGrid);
        assert!(!wb.read_with(vcx, |wb, _| wb.snaps.grid));
    }

    #[gpui::test]
    fn what_is_typed_goes_in_the_shape_and_is_undone_at_once(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        draw(&wb, vcx, "Rectangle");
        drag(&wb, vcx, (50., 50.), (250., 150.), Modifiers::default());
        let text = |wb: &Workbook| {
            let id = wb.state.selected_drawing().unwrap().id;
            wb.state.shape_text(id).unwrap()
        };
        vcx.simulate_input("Hi");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("enter");
        vcx.simulate_input("you");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| text(wb)), "Hi\nyou");
        vcx.simulate_keystrokes("shift-home backspace");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| text(wb)), "Hi\n");
        // Escape leaves the text, the shape still selected.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.typing_shape().is_none()));
        vcx.dispatch_action(crate::workbook::Undo);
        wb.read_with(vcx, |wb, _| {
            let shape = wb.state.drawings().next().unwrap().id;
            assert_eq!(wb.state.shape_text(shape).unwrap(), "");
        });
        // A text box is typed in as soon as it is drawn.
        draw(&wb, vcx, "Text Box");
        drag(&wb, vcx, (300., 50.), (450., 100.), Modifiers::default());
        vcx.simulate_input("Note");
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| text(wb)), "Note");
    }

    #[gpui::test]
    fn handles_turn_a_shape_and_change_its_form(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        draw(&wb, vcx, "Rectangle: Rounded Corners");
        drag(&wb, vcx, (100., 100.), (300., 200.), Modifiers::default());
        let place = |wb: &Workbook| object_of(&selected(wb).0).unwrap().place;
        // The handle over it, a quarter round to the right.
        let from = (200., 100. - TURN_UP);
        drag(&wb, vcx, from, (300., 150.), Modifiers::default());
        wb.read_with(vcx, |wb, _| {
            assert_eq!(place(wb).turn, 90.);
            // Its box on the sheet is on its side about the same middle.
            let (_, rect) = selected(wb);
            assert!((rect.w - 100.).abs() < 1. && (rect.h - 200.).abs() < 1.);
            assert!((rect.x - 150.).abs() < 1. && (rect.y - 50.).abs() < 1.);
        });
        vcx.dispatch_action(crate::workbook::Undo);
        wb.update(vcx, |wb, cx| {
            let id = wb.state.drawings().next().unwrap().id;
            wb.update(cx, |s| s.select_drawing(Some(id)));
        });
        vcx.run_until_parked();
        // The yellow handle, a sixth of the height in from the corner, to
        // the middle of the top: as round as can be.
        let grip = 100. * 0.166_67;
        let from = (100. + grip, 100.);
        drag(&wb, vcx, from, (150., 100.), Modifiers::default());
        wb.read_with(vcx, |wb, _| {
            let (drawing, _) = selected(wb);
            let Some(Geometry::Preset { adjusts, .. }) = geometry_of(&drawing) else {
                panic!("{:?}", drawing.kind);
            };
            assert!(
                adjusts
                    .iter()
                    .any(|(name, v)| name == "adj" && (*v - 50_000.).abs() < 500.),
                "{adjusts:?}"
            );
        });
    }

    #[gpui::test]
    fn several_are_selected_with_ctrl_and_dragged_together(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        for x in [50., 250.] {
            draw(&wb, vcx, "Rectangle");
            drag(&wb, vcx, (x, 50.), (x + 100., 100.), Modifiers::default());
        }
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        let count = |wb: &Workbook| wb.state.selected_drawings().len();
        let press = |vcx: &mut VisualTestContext, x, keys| {
            drag(&wb, vcx, (x, 75.), (x, 75.), keys);
        };
        press(vcx, 100., ctrl);
        assert_eq!(wb.read_with(vcx, |wb, _| count(wb)), 2);
        drag(&wb, vcx, (300., 75.), (330., 95.), Modifiers::default());
        wb.read_with(vcx, |wb, _| {
            assert_eq!(count(wb), 2);
            let lefts = wb
                .state
                .drawings()
                .map(|d| wb.state.anchor_rect(&d.anchor).x);
            let lefts: Vec<f32> = lefts.map(f32::round).collect();
            assert_eq!(lefts, [80., 280.]);
        });
        // A press alone on one of them selects it alone, and with Ctrl
        // takes it out.
        press(vcx, 330., ctrl);
        assert_eq!(wb.read_with(vcx, |wb, _| count(wb)), 1);
        press(vcx, 330., ctrl);
        press(vcx, 330., Modifiers::default());
        assert_eq!(wb.read_with(vcx, |wb, _| count(wb)), 1);
    }

    #[gpui::test]
    fn colours_and_sizes_are_given_to_the_shape(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        draw(&wb, vcx, "Diamond");
        drag(&wb, vcx, (50., 50.), (150., 150.), Modifiers::default());
        vcx.dispatch_action(ShapeFillGallery);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            assert!(wb.is_modal());
            wb.pick_shape_color(Paint::Fill, Some(ShapeColor::rgb(0xFF_0000)), window, cx);
            wb.update(cx, |s| {
                s.size_drawings(typed_length("2"), None);
            });
        });
        wb.read_with(vcx, |wb, _| {
            let (drawing, rect) = selected(wb);
            assert_eq!(rect.w, 192.);
            let zcel_core::shape::ObjectKind::Shape(shape) = &object_of(&drawing).unwrap().kind
            else {
                panic!("no shape");
            };
            assert_eq!(shape.fill, Some(Fill::Solid(ShapeColor::rgb(0xFF_0000))));
            let facts = wb.ribbon_facts_for_tests();
            assert_eq!(facts.object_size.unwrap().1, "2\"");
        });
    }

    #[gpui::test]
    fn the_text_and_the_effects_of_a_shape_are_chosen(cx: &mut TestAppContext) {
        use crate::workbook::picture_tools::PictureShadows;
        let (wb, vcx) = window(cx);
        draw(&wb, vcx, "Rectangle");
        drag(&wb, vcx, (50., 50.), (150., 100.), Modifiers::default());
        let shape = |wb: &Workbook| {
            let (drawing, _) = selected(wb);
            let zcel_core::shape::ObjectKind::Shape(shape) = &object_of(&drawing).unwrap().kind
            else {
                panic!("no shape");
            };
            (**shape).clone()
        };
        // Undo lets go of the shape.
        let again = |s: &mut crate::state::GridState| {
            let id = s.drawings().next().unwrap().id;
            s.select_drawing(Some(id));
        };
        let color = |wb: &Workbook| wb.state.shape_look().unwrap().color;
        wb.update(vcx, |wb, cx| {
            let text = ShapeEdit::Text("Hello".into());
            wb.edit_shapes(vec![text], cx);
        });
        vcx.dispatch_action(ShapeTextGallery);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            assert!(wb.is_modal());
            wb.pick_shape_color(Paint::Text, Some(ShapeColor::theme(5)), window, cx);
            assert_eq!(color(wb), Some(ShapeColor::theme(5)));
            wb.update(cx, |s| {
                s.undo();
                again(s);
            });
            assert_ne!(color(wb), Some(ShapeColor::theme(5)));
        });
        // The button gives the colour chosen last.
        vcx.dispatch_action(ApplyShapeText);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(color(wb), Some(ShapeColor::theme(5)));
        });
        vcx.dispatch_action(PictureShadows);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            assert!(wb.is_modal(), "the gallery of shadows opens for a shape");
            let samples = wb.picture_samples_for_tests();
            assert_eq!(samples.iter().filter(|has| **has).count(), 1, "No Shadow");
            assert!(shape(wb).effects.shadow.is_none());
            wb.pick_effect_for_tests(1, window, cx);
            assert!(shape(wb).effects.shadow.is_some());
            wb.update(cx, |s| {
                s.undo();
                again(s);
            });
            assert!(shape(wb).effects.shadow.is_none(), "one step");
        });
    }

    #[gpui::test]
    fn keys_size_turn_and_move_the_shape(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        draw(&wb, vcx, "Rectangle");
        drag(&wb, vcx, (50., 50.), (150., 100.), Modifiers::default());
        vcx.simulate_keystrokes("shift-right shift-down alt-right right");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let (drawing, rect) = selected(wb);
            assert_eq!(object_of(&drawing).unwrap().place.turn, TURN_STEP);
            assert!((rect.w - 110.).abs() < 1., "{rect:?}");
            assert!((rect.h - 45.5).abs() < 1., "{rect:?}");
            assert!(rect.x > 50.);
        });
    }

    #[test]
    fn lengths_are_typed_in_inches_or_with_their_unit() {
        assert_eq!(typed_length("1.5\""), Some(144.));
        assert_eq!(typed_length("2,54 cm"), Some(96.));
        assert_eq!(typed_length("72pt"), Some(96.));
        assert_eq!(typed_length("-1"), None);
        assert_eq!(typed_length("1 mile"), None);
        assert_eq!(inches(100.), "1.04\"");
    }

    #[test]
    fn a_turned_shape_is_pulled_with_its_far_corner_kept() {
        let place = Place {
            turn: 90.,
            ..Place::default()
        };
        // 100 wide and 40 high, on its side.
        let rect = Rect {
            x: 100.,
            y: 100.,
            w: 40.,
            h: 100.,
        };
        // Its right side is the lower one: pulled down, it is longer.
        let right = Handle { dx: 1, dy: 0 };
        let new = pull_turned(right, rect, &place, (0., 30.), false, 0.);
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(new.y, 100.) && near(new.h, 130.), "{new:?}");
        assert!(near(new.x, 100.) && near(new.w, 40.), "{new:?}");
    }

    #[test]
    fn shift_draws_squares_and_level_lines() {
        let rect = |label, to| drawn_rect(by_label(label).unwrap(), (10., 10.), to, true);
        let (square, _) = rect("Rectangle", (60., 30.));
        assert_eq!((square.w, square.h), (50., 50.));
        let (line, flips) = rect("Line", (0., 12.));
        assert_eq!((line.x, line.w, line.h), (0., 10., 0.));
        assert_eq!(flips, (true, false));
    }
}
