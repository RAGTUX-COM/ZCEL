//! The design tokens of `docs/design.md` section 2 that do not change
//! with the theme: the neutral and brand colour ramps the themes are
//! built from, the type ramp, the spacing scale, radii, stroke widths,
//! shadows and motion, and the interface font of section 5.1. The
//! colours that do change with the theme are in [`super::theme`].
//!
//! Views take every colour and size from here or from `theme::colors`;
//! `tests::no_view_holds_a_colour_or_type_size_of_its_own` holds them
//! to it. The whole set of the document is here, so some tokens wait
//! for the surface that uses them (F1 to F4 of the roadmap).
#![allow(dead_code)]

use std::time::Duration;

use gpui::{BoxShadow, Corners, FontWeight, Pixels, SharedString, Styled, Window, point, px};

/// An opaque colour `0xRRGGBB` as the `0xRRGGBBAA` the themes hold.
pub const fn opaque(rgb: u32) -> u32 {
    (rgb << 8) | 0xff
}

macro_rules! ramp {
    ($(#[$doc:meta])* $table:ident: $($name:ident = $step:literal, $rgb:literal;)*) => {
        $(pub const $name: u32 = opaque($rgb);)*
        $(#[$doc])*
        pub const $table: &[(u32, u32)] = &[$(($step, $name)),*];
    };
}

ramp! {
    /// Fluent 2's grey ramp, each step with its colour (section 2.1).
    GREYS:
    GREY_0 = 0, 0x000000;
    GREY_4 = 4, 0x0A0A0A;
    GREY_8 = 8, 0x141414;
    GREY_12 = 12, 0x1F1F1F;
    GREY_14 = 14, 0x242424;
    GREY_16 = 16, 0x292929;
    GREY_22 = 22, 0x383838;
    GREY_24 = 24, 0x3D3D3D;
    GREY_26 = 26, 0x424242;
    GREY_32 = 32, 0x525252;
    GREY_36 = 36, 0x5C5C5C;
    GREY_38 = 38, 0x616161;
    GREY_40 = 40, 0x666666;
    GREY_44 = 44, 0x707070;
    GREY_46 = 46, 0x757575;
    GREY_50 = 50, 0x808080;
    GREY_52 = 52, 0x858585;
    GREY_54 = 54, 0x8A8A8A;
    GREY_60 = 60, 0x999999;
    GREY_68 = 68, 0xADADAD;
    GREY_74 = 74, 0xBDBDBD;
    GREY_82 = 82, 0xD1D1D1;
    GREY_84 = 84, 0xD6D6D6;
    GREY_88 = 88, 0xE0E0E0;
    GREY_92 = 92, 0xEBEBEB;
    GREY_94 = 94, 0xF0F0F0;
    GREY_96 = 96, 0xF5F5F5;
    GREY_98 = 98, 0xFAFAFA;
    GREY_100 = 100, 0xFFFFFF;
}

ramp! {
    /// The brand ramp built on Excel's green, each shade with its colour
    /// (section 2.2).
    BRANDS:
    BRAND_10 = 10, 0x031A0D;
    BRAND_20 = 20, 0x052714;
    BRAND_30 = 30, 0x07331B;
    BRAND_40 = 40, 0x084022;
    BRAND_50 = 50, 0x0A502A;
    BRAND_60 = 60, 0x0C5E31;
    BRAND_70 = 70, 0x0F703B;
    BRAND_80 = 80, 0x107C41;
    BRAND_90 = 90, 0x219450;
    BRAND_100 = 100, 0x37A660;
    BRAND_110 = 110, 0x60BD82;
    BRAND_120 = 120, 0x76C693;
    BRAND_130 = 130, 0x96D4AD;
    BRAND_140 = 140, 0xB3DFC3;
    BRAND_150 = 150, 0xCDEAD7;
    BRAND_160 = 160, 0xE9F6EE;
}

/// The green of the grid's selection, which is not on the brand ramp
/// and is the same in light and dark.
pub const GRID_SELECTION: u32 = opaque(0x217346);

/// One step of the type ramp: sizes in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeStyle {
    pub size: f32,
    pub line: f32,
    pub weight: f32,
}

const fn type_style(size: f32, line: f32, weight: f32) -> TypeStyle {
    TypeStyle { size, line, weight }
}

/// The weights of the ramp. Semibold is weight 600 of the interface
/// family; a family without one (DejaVu Sans) is matched to its 700 by
/// the system's font matching.
pub const WEIGHT_REGULAR: f32 = 400.;
pub const WEIGHT_SEMIBOLD: f32 = 600.;

/// Ribbon group labels, the status bar.
pub const TYPE_CAPTION: TypeStyle = type_style(11., 14., WEIGHT_REGULAR);
/// Commands, combo boxes, menus, dialogs, the title bar.
pub const TYPE_BODY: TypeStyle = type_style(12., 16., WEIGHT_REGULAR);
/// Menu section headers, dialog titles.
pub const TYPE_BODY_STRONG: TypeStyle = type_style(12., 16., WEIGHT_SEMIBOLD);
/// Ribbon tabs, grid headers (10 pt).
pub const TYPE_TAB: TypeStyle = type_style(13.33, 18., WEIGHT_REGULAR);
pub const TYPE_TAB_SELECTED: TypeStyle = type_style(13.33, 18., WEIGHT_SEMIBOLD);
/// Sheet tabs.
pub const TYPE_SHEET: TypeStyle = type_style(14., 20., WEIGHT_REGULAR);
pub const TYPE_SHEET_SELECTED: TypeStyle = type_style(14., 20., WEIGHT_SEMIBOLD);
/// A task pane's title.
pub const TYPE_PANE_TITLE: TypeStyle = type_style(15., 20., WEIGHT_SEMIBOLD);
/// Backstage headings.
pub const TYPE_TITLE: TypeStyle = type_style(20., 28., WEIGHT_SEMIBOLD);

/// The spacing scale, in logical pixels.
///
/// GPUI's spacing helpers are this scale under other names when the
/// window's rem is [`REM`]: `_0p5` is `SPACE_2`, `_1` `SPACE_4`, `_1p5`
/// `SPACE_6`, `_2` `SPACE_8`, `_2p5` `SPACE_10`, `_3` `SPACE_12`, `_4`
/// `SPACE_16`, `_5` `SPACE_20`, `_6` `SPACE_24` and `_8` `SPACE_32`
/// (`gap_2()` is a gap of `SPACE_8`). The views spell the scale that
/// way; `tests::gpui_spacing_helpers_are_the_scale` holds the two
/// together.
pub const SPACE_0: f32 = 0.;
pub const SPACE_2: f32 = 2.;
pub const SPACE_4: f32 = 4.;
pub const SPACE_6: f32 = 6.;
pub const SPACE_8: f32 = 8.;
pub const SPACE_10: f32 = 10.;
pub const SPACE_12: f32 = 12.;
pub const SPACE_16: f32 = 16.;
pub const SPACE_20: f32 = 20.;
pub const SPACE_24: f32 = 24.;
pub const SPACE_32: f32 = 32.;

/// The window's rem in logical pixels, which GPUI's spacing helpers
/// multiply (a helper's `_1` is a quarter of it).
pub const REM: f32 = 16.;

/// Corner radii.
pub const RADIUS_NONE: f32 = 0.;
/// The ends of a tab underline.
pub const RADIUS_SMALL: f32 = 2.;
/// Every control, menus and flyouts.
pub const RADIUS_MEDIUM: f32 = 4.;
/// Surfaces: the ribbon body, dialogs; the window's corners on Linux.
pub const RADIUS_XLARGE: f32 = 8.;

/// Every border and separator.
pub const STROKE_THIN: f32 = 1.;
/// Tab underlines, the focus ring.
pub const STROKE_THICK: f32 = 2.;

/// The width of one device pixel in `window`, for gridlines, header
/// lines and the borders of the formula bar's boxes.
pub fn stroke_hairline(window: &Window) -> Pixels {
    px(1. / window.scale_factor())
}

/// The height of a control: a button, a combo box, a field.
pub const CONTROL_H: f32 = 24.;
/// The side of an icon in a control.
pub const ICON: f32 = 16.;

/// One of the two box shadows of a Fluent shadow: its drop, its blur
/// and the alpha of its black in a light theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowLayer {
    pub y: f32,
    pub blur: f32,
    pub alpha: f32,
}

/// A Fluent shadow: an ambient and a key box shadow, both black.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub ambient: ShadowLayer,
    pub key: ShadowLayer,
}

const AMBIENT_ALPHA: f32 = 0.12;
const KEY_ALPHA: f32 = 0.14;

const fn shadow(ambient_blur: f32, key: f32) -> Shadow {
    Shadow {
        ambient: ShadowLayer {
            y: 0.,
            blur: ambient_blur,
            alpha: AMBIENT_ALPHA,
        },
        key: ShadowLayer {
            y: key,
            blur: key * 2.,
            alpha: KEY_ALPHA,
        },
    }
}

/// The search box of the title bar.
pub const SHADOW2: Shadow = shadow(2., 1.);
/// The ribbon body.
pub const SHADOW4: Shadow = shadow(2., 2.);
/// The mini toolbar, tooltips.
pub const SHADOW8: Shadow = shadow(2., 4.);
/// Menus, flyouts, dropdown lists.
pub const SHADOW16: Shadow = shadow(2., 8.);
/// Dialogs.
pub const SHADOW64: Shadow = shadow(8., 32.);

impl Shadow {
    /// The two box shadows GPUI draws; in a dark theme the alphas
    /// double.
    pub fn box_shadows(self, dark: bool) -> Vec<BoxShadow> {
        let factor = if dark { 2. } else { 1. };
        [self.ambient, self.key]
            .into_iter()
            .map(|layer| BoxShadow {
                color: gpui::hsla(0., 0., 0., layer.alpha * factor),
                offset: point(px(0.), px(layer.y)),
                blur_radius: px(layer.blur),
                spread_radius: px(0.),
                inset: false,
            })
            .collect()
    }
}

/// Motion: Fluent 2's durations.
pub const DURATION_ULTRA_FAST: Duration = Duration::from_millis(50);
pub const DURATION_FASTER: Duration = Duration::from_millis(100);
pub const DURATION_FAST: Duration = Duration::from_millis(150);
pub const DURATION_NORMAL: Duration = Duration::from_millis(200);
pub const DURATION_GENTLE: Duration = Duration::from_millis(250);
pub const DURATION_SLOW: Duration = Duration::from_millis(300);

/// A cubic Bézier easing curve from (0, 0) to (1, 1), by its two control
/// points `[x1, y1, x2, y2]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve(pub [f32; 4]);

/// For things entering.
pub const CURVE_DECELERATE_MID: Curve = Curve([0., 0., 0., 1.]);
/// For things leaving.
pub const CURVE_ACCELERATE_MID: Curve = Curve([1., 0., 1., 1.]);
/// For things moving.
pub const CURVE_EASY_EASE: Curve = Curve([0.33, 0., 0.67, 1.]);
pub const CURVE_LINEAR: Curve = Curve([0., 0., 1., 1.]);

impl Curve {
    /// How far along the change is when `t` of its time (0 to 1) has
    /// passed.
    pub fn ease(self, t: f32) -> f32 {
        let [x1, y1, x2, y2] = self.0;
        let t = t.clamp(0., 1.);
        let bezier = |a: f32, b: f32, s: f32| {
            let r = 1. - s;
            3. * r * r * s * a + 3. * r * s * s * b + s * s * s
        };
        // The curve's parameter at which x is `t`, by bisection: x rises
        // with the parameter, since both control points lie in 0 to 1.
        let (mut low, mut high) = (0_f32, 1_f32);
        for _ in 0..24 {
            let mid = (low + high) / 2.;
            if bezier(x1, x2, mid) < t {
                low = mid;
            } else {
                high = mid;
            }
        }
        bezier(y1, y2, (low + high) / 2.)
    }
}

/// The families of the interface font, the first installed one winning
/// (section 5.1). No font is bundled.
#[cfg(target_os = "windows")]
pub const INTERFACE_FONTS: &[&str] = &["Segoe UI"];
#[cfg(target_os = "macos")]
pub const INTERFACE_FONTS: &[&str] = &[SYSTEM_FONT, "Helvetica Neue"];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const INTERFACE_FONTS: &[&str] = &["Selawik", "Inter", "Noto Sans", "Cantarell", "DejaVu Sans"];

/// GPUI's name for the system's own interface font, which ends every
/// stack.
pub const SYSTEM_FONT: &str = ".SystemUIFont";

/// The first family of `stack` among the `installed` ones, or the
/// system's font when none is. A name with a leading dot is the system's
/// and always there.
pub fn first_installed(stack: &[&'static str], installed: &[String]) -> &'static str {
    stack
        .iter()
        .copied()
        .find(|family| {
            family.starts_with('.') || installed.iter().any(|i| i.eq_ignore_ascii_case(family))
        })
        .unwrap_or(SYSTEM_FONT)
}

/// The interface font's family on this machine, found once.
pub fn interface_font(cx: &gpui::App) -> SharedString {
    static FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    SharedString::new_static(
        FAMILY.get_or_init(|| first_installed(INTERFACE_FONTS, &cx.text_system().all_font_names())),
    )
}

/// The tokens as styles of an element.
pub trait TokenStyle: Styled + Sized {
    /// Text in a step of the type ramp: its size, line height and weight.
    fn type_style(self, style: TypeStyle) -> Self {
        self.text_size(px(style.size))
            .line_height(px(style.line))
            .font_weight(FontWeight(style.weight))
    }
    fn type_caption(self) -> Self {
        self.type_style(TYPE_CAPTION)
    }
    fn type_body(self) -> Self {
        self.type_style(TYPE_BODY)
    }
    fn type_body_strong(self) -> Self {
        self.type_style(TYPE_BODY_STRONG)
    }
    fn type_tab(self) -> Self {
        self.type_style(TYPE_TAB)
    }
    fn type_sheet(self) -> Self {
        self.type_style(TYPE_SHEET)
    }
    fn type_sheet_selected(self) -> Self {
        self.type_style(TYPE_SHEET_SELECTED)
    }
    /// The weight of the ramp's strong steps, on text of any size.
    fn semibold(self) -> Self {
        self.font_weight(FontWeight(WEIGHT_SEMIBOLD))
    }
    /// The corners of the ends of a tab underline.
    fn radius_small(self) -> Self {
        self.rounded(px(RADIUS_SMALL))
    }
    /// The small corners on a part of a sheet drawn at `zoom`: a
    /// slicer's buttons.
    fn radius_small_at(self, zoom: f32) -> Self {
        self.rounded(px(RADIUS_SMALL * zoom))
    }
    /// The corners of a control, a menu or a flyout.
    fn radius_medium(self) -> Self {
        self.rounded(px(RADIUS_MEDIUM))
    }
    /// The bottom corners alone, as a control's: the active sheet tab.
    fn radius_medium_bottom(self) -> Self {
        self.rounded_b(px(RADIUS_MEDIUM))
    }
    /// A border of one device pixel on every side: the boxes of the
    /// formula bar.
    fn hairline(self, window: &Window) -> Self {
        let width = stroke_hairline(window);
        self.border_t(width)
            .border_r(width)
            .border_b(width)
            .border_l(width)
    }
    /// The corners of a surface: a dialog, the ribbon body.
    fn radius_xlarge(self) -> Self {
        self.rounded(px(RADIUS_XLARGE))
    }
    /// The window's own corners, on a part that lies in them, where zcel
    /// draws the window's frame (Linux): `corners` says which it reaches
    /// and are rounded. A surface's radius, as the ribbon body's.
    fn radius_window(self, corners: Corners<bool>) -> Self {
        let r = px(RADIUS_XLARGE);
        let mut el = self;
        if corners.top_left {
            el = el.rounded_tl(r);
        }
        if corners.top_right {
            el = el.rounded_tr(r);
        }
        if corners.bottom_right {
            el = el.rounded_br(r);
        }
        if corners.bottom_left {
            el = el.rounded_bl(r);
        }
        el
    }
    /// The corners of a pill: a scroll bar's thumb, a switch.
    fn radius_circular(self) -> Self {
        self.rounded_full()
    }
    /// One of the shadows, in the strength of the theme in force.
    fn elevation(self, shadow: Shadow) -> Self {
        self.shadow(shadows(shadow))
    }
}

/// The box shadows of `shadow` in the theme in force: twice as strong in
/// a dark theme, none in a contrast theme, where a surface is told from
/// its neighbour by its border (`docs/design.md` section 7).
pub fn shadows(shadow: Shadow) -> Vec<BoxShadow> {
    let theme = super::theme::current();
    if theme.contrast {
        return Vec::new();
    }
    shadow.box_shadows(theme.dark)
}

impl<E: Styled> TokenStyle for E {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ramp against the hex column of its table in `docs/design.md`.
    fn assert_ramp(ramp: &[(u32, u32)], table: &[(u32, &str)]) {
        assert_eq!(ramp.len(), table.len(), "as many steps as the document");
        for (&(step, colour), &(doc_step, hex)) in ramp.iter().zip(table) {
            assert_eq!(step, doc_step);
            let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap();
            assert_eq!(colour, opaque(rgb), "step {step} is {hex}");
        }
    }

    #[test]
    fn neutral_ramp_is_the_documents() {
        assert_ramp(
            GREYS,
            &[
                (0, "#000000"),
                (4, "#0A0A0A"),
                (8, "#141414"),
                (12, "#1F1F1F"),
                (14, "#242424"),
                (16, "#292929"),
                (22, "#383838"),
                (24, "#3D3D3D"),
                (26, "#424242"),
                (32, "#525252"),
                (36, "#5C5C5C"),
                (38, "#616161"),
                (40, "#666666"),
                (44, "#707070"),
                (46, "#757575"),
                (50, "#808080"),
                (52, "#858585"),
                (54, "#8A8A8A"),
                (60, "#999999"),
                (68, "#ADADAD"),
                (74, "#BDBDBD"),
                (82, "#D1D1D1"),
                (84, "#D6D6D6"),
                (88, "#E0E0E0"),
                (92, "#EBEBEB"),
                (94, "#F0F0F0"),
                (96, "#F5F5F5"),
                (98, "#FAFAFA"),
                (100, "#FFFFFF"),
            ],
        );
    }

    /// The grey ramp is named by lightness: a step is its percentage of
    /// white, to within the rounding Fluent's own table shows.
    #[test]
    fn neutral_steps_are_their_lightness() {
        for &(step, colour) in GREYS {
            let [r, g, b, a] = colour.to_be_bytes();
            assert_eq!((r, g, a), (b, b, 0xff), "step {step} is an opaque grey");
            let lightness = f32::from(r) / 255. * 100.;
            assert!(
                (lightness - step as f32).abs() <= 1.,
                "step {step} is {lightness}% of white"
            );
        }
    }

    #[test]
    fn brand_ramp_is_the_documents() {
        assert_ramp(
            BRANDS,
            &[
                (10, "#031A0D"),
                (20, "#052714"),
                (30, "#07331B"),
                (40, "#084022"),
                (50, "#0A502A"),
                (60, "#0C5E31"),
                (70, "#0F703B"),
                (80, "#107C41"),
                (90, "#219450"),
                (100, "#37A660"),
                (110, "#60BD82"),
                (120, "#76C693"),
                (130, "#96D4AD"),
                (140, "#B3DFC3"),
                (150, "#CDEAD7"),
                (160, "#E9F6EE"),
            ],
        );
        assert_eq!(GRID_SELECTION, 0x217346ff);
    }

    /// The brand ramp lightens from shade to shade.
    #[test]
    fn brand_ramp_rises() {
        let sum = |c: u32| {
            c.to_be_bytes()[..3]
                .iter()
                .map(|&b| u32::from(b))
                .sum::<u32>()
        };
        for pair in BRANDS.windows(2) {
            assert!(
                sum(pair[0].1) < sum(pair[1].1),
                "{} to {}",
                pair[0].0,
                pair[1].0
            );
        }
    }

    #[test]
    fn type_ramp_is_the_documents() {
        let table = [
            (TYPE_CAPTION, 11., 14., 400.),
            (TYPE_BODY, 12., 16., 400.),
            (TYPE_BODY_STRONG, 12., 16., 600.),
            (TYPE_TAB, 13.33, 18., 400.),
            (TYPE_TAB_SELECTED, 13.33, 18., 600.),
            (TYPE_SHEET, 14., 20., 400.),
            (TYPE_SHEET_SELECTED, 14., 20., 600.),
            (TYPE_PANE_TITLE, 15., 20., 600.),
            (TYPE_TITLE, 20., 28., 600.),
        ];
        for (style, size, line, weight) in table {
            assert_eq!((style.size, style.line, style.weight), (size, line, weight));
            assert!(style.line > style.size, "a line holds its text");
        }
        // Semibold is the weight GPUI calls so.
        assert_eq!(FontWeight(WEIGHT_SEMIBOLD), FontWeight::SEMIBOLD);
        assert_eq!(FontWeight(WEIGHT_REGULAR), FontWeight::NORMAL);
    }

    #[test]
    fn spacing_radii_and_strokes_are_the_documents() {
        assert_eq!(
            [
                SPACE_0, SPACE_2, SPACE_4, SPACE_6, SPACE_8, SPACE_10, SPACE_12, SPACE_16,
                SPACE_20, SPACE_24, SPACE_32
            ],
            [0., 2., 4., 6., 8., 10., 12., 16., 20., 24., 32.]
        );
        assert_eq!(
            [RADIUS_NONE, RADIUS_SMALL, RADIUS_MEDIUM, RADIUS_XLARGE],
            [0., 2., 4., 8.]
        );
        assert_eq!([STROKE_THIN, STROKE_THICK], [1., 2.]);
        assert_eq!(CONTROL_H, 24.);
    }

    /// The helpers the views space with are the scale: GPUI multiplies
    /// the window's rem, 16 pixels unless something changes it, by these
    /// factors (`gpui-pre-macros/src/styles.rs`).
    #[test]
    fn gpui_spacing_helpers_are_the_scale() {
        let helpers = [
            (0.125, SPACE_2),
            (0.25, SPACE_4),
            (0.375, SPACE_6),
            (0.5, SPACE_8),
            (0.625, SPACE_10),
            (0.75, SPACE_12),
            (1., SPACE_16),
            (1.25, SPACE_20),
            (1.5, SPACE_24),
            (2., SPACE_32),
        ];
        for (rems, space) in helpers {
            assert_eq!(gpui::rems(rems).to_pixels(px(REM)), px(space));
        }
    }

    #[test]
    fn shadows_are_the_documents() {
        // (token, ambient blur, key drop, key blur)
        let table = [
            (SHADOW2, 2., 1., 2.),
            (SHADOW4, 2., 2., 4.),
            (SHADOW8, 2., 4., 8.),
            (SHADOW16, 2., 8., 16.),
            (SHADOW64, 8., 32., 64.),
        ];
        for (shadow, ambient_blur, key_y, key_blur) in table {
            assert_eq!(
                (shadow.ambient.y, shadow.ambient.blur, shadow.ambient.alpha),
                (0., ambient_blur, 0.12)
            );
            assert_eq!(
                (shadow.key.y, shadow.key.blur, shadow.key.alpha),
                (key_y, key_blur, 0.14)
            );
            let light = shadow.box_shadows(false);
            let dark = shadow.box_shadows(true);
            assert_eq!((light.len(), dark.len()), (2, 2));
            assert_eq!((light[0].color.a, light[1].color.a), (0.12, 0.14));
            assert_eq!((dark[0].color.a, dark[1].color.a), (0.24, 0.28));
            assert_eq!(light[1].offset, point(px(0.), px(key_y)));
            assert_eq!(light[1].blur_radius, px(key_blur));
        }
    }

    #[test]
    fn motion_is_the_documents() {
        let millis = [
            DURATION_ULTRA_FAST,
            DURATION_FASTER,
            DURATION_FAST,
            DURATION_NORMAL,
            DURATION_GENTLE,
            DURATION_SLOW,
        ]
        .map(|d| d.as_millis());
        assert_eq!(millis, [50, 100, 150, 200, 250, 300]);
        assert_eq!(CURVE_DECELERATE_MID.0, [0., 0., 0., 1.]);
        assert_eq!(CURVE_ACCELERATE_MID.0, [1., 0., 1., 1.]);
        assert_eq!(CURVE_EASY_EASE.0, [0.33, 0., 0.67, 1.]);
        assert_eq!(CURVE_LINEAR.0, [0., 0., 1., 1.]);
    }

    #[test]
    fn curves_ease_from_start_to_end() {
        for curve in [
            CURVE_DECELERATE_MID,
            CURVE_ACCELERATE_MID,
            CURVE_EASY_EASE,
            CURVE_LINEAR,
        ] {
            assert!(curve.ease(0.).abs() < 1e-3);
            assert!((curve.ease(1.) - 1.).abs() < 1e-3);
            let mut last = 0.;
            for i in 0..=20 {
                let at = curve.ease(i as f32 / 20.);
                assert!(at >= last - 1e-4, "{curve:?} never goes back");
                last = at;
            }
        }
        assert!((CURVE_LINEAR.ease(0.3) - 0.3).abs() < 1e-3);
        assert!((CURVE_EASY_EASE.ease(0.5) - 0.5).abs() < 1e-3);
        // Entering things are mostly there at half time; leaving ones
        // have hardly moved.
        assert!(CURVE_DECELERATE_MID.ease(0.5) > 0.8);
        assert!(CURVE_ACCELERATE_MID.ease(0.5) < 0.2);
    }

    #[test]
    fn the_first_installed_family_wins() {
        let installed = ["Noto Sans".to_string(), "dejavu sans".to_string()];
        let linux = ["Selawik", "Inter", "Noto Sans", "Cantarell", "DejaVu Sans"];
        assert_eq!(first_installed(&linux, &installed), "Noto Sans");
        assert_eq!(first_installed(&linux, &installed[1..]), "DejaVu Sans");
        assert_eq!(first_installed(&linux, &[]), SYSTEM_FONT);
        // The system's font needs no listing.
        assert_eq!(
            first_installed(&[SYSTEM_FONT, "Helvetica Neue"], &[]),
            SYSTEM_FONT
        );
        #[cfg(target_os = "windows")]
        assert_eq!(INTERFACE_FONTS, ["Segoe UI"]);
    }

    /// The view files: everything under `workbook/` and `workbook.rs`
    /// but the two token modules.
    fn view_files() -> Vec<(String, String)> {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut dirs = vec![src.join("workbook")];
        let mut files = vec![src.join("workbook.rs")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        files
            .into_iter()
            .filter(|p| !p.ends_with("workbook/tokens.rs") && !p.ends_with("workbook/theme.rs"))
            .map(|p| {
                let text = std::fs::read_to_string(&p).unwrap();
                (p.file_name().unwrap().to_string_lossy().into_owned(), text)
            })
            .collect()
    }

    /// Whether `needle` is in `line` where `ok_before` does not come
    /// right before it.
    fn has(line: &str, needle: &str, ok_before: &[&str]) -> bool {
        line.match_indices(needle)
            .any(|(at, _)| !ok_before.iter().any(|b| line[..at].ends_with(b)))
    }

    /// No view makes an interface colour, a type size, a radius or a
    /// shadow of its own: they come from `theme::colors` and from here.
    /// The colours of documents (cell colours, palettes, presets), which
    /// are `zcel_core`'s `Color` or plain numbers, are not the
    /// interface's and are let be; so is the text of cells, whose size
    /// is the cell's.
    #[test]
    fn no_view_holds_a_colour_or_type_size_of_its_own() {
        // What GPUI makes a colour from a literal with, and its named
        // sizes, radii and shadows.
        let literal_colour = [
            "rgb(0",
            "rgba(0",
            "gpui::hsla(",
            "gpui::black()",
            "gpui::white()",
            "gpui::red()",
            "gpui::green()",
            "gpui::blue()",
            "gpui::yellow()",
        ];
        let own_style = [
            ".text_xs()",
            ".text_sm()",
            ".text_base()",
            ".text_lg()",
            ".text_xl()",
            ".rounded_",
            ".shadow_",
            ".text_size(px(1",
            ".text_size(px(2",
            ".rounded(px(",
        ];
        let mut found = Vec::new();
        for (file, text) in view_files() {
            for (number, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap();
                let colour = literal_colour.iter().any(|c| {
                    // A document's colour: `Color::rgb(0x…)`.
                    has(code, c, &["Color::", "_"])
                });
                // `rounded_full` is the circular radius under GPUI's name.
                let style = own_style
                    .iter()
                    .any(|s| code.contains(s) && !code.contains(".rounded_full()"));
                if colour || style {
                    found.push(format!("{file}:{}: {}", number + 1, line.trim()));
                }
            }
        }
        assert!(
            found.is_empty(),
            "not from the tokens:\n{}",
            found.join("\n")
        );
    }

    /// The check above finds what it looks for.
    #[test]
    fn the_check_knows_a_colour_literal() {
        let ok = ["Color::", "_"];
        assert!(has(".bg(gpui::rgb(0x1f1f1f))", "rgb(0", &ok));
        assert!(has(".bg(rgb(0xffffff))", "rgb(0", &ok));
        assert!(!has("Some(Color::rgb(0xFF0000))", "rgb(0", &ok));
        assert!(!has("tint_rgb(0, 1)", "rgb(0", &ok));
    }
}
