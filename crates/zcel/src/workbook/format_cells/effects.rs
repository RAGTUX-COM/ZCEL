//! Fill Effects, over the Fill page of Format Cells: a gradient of two
//! colours by its shading style and variant, as Excel's dialog makes it.

use super::fill::gradient_picture;
use super::*;
use zcel_core::{Gradient, GradientFill, GradientKind};

const EFFECTS_W: f32 = 446.;
const COLOR_W: f32 = 132.;
const VARIANT_W: f32 = 66.;
const VARIANT_H: f32 = 52.;
const SAMPLE_W: f32 = 90.;
const SAMPLE_H: f32 = 62.;

/// The way a gradient runs, by Excel's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shading {
    Horizontal,
    Vertical,
    DiagonalUp,
    DiagonalDown,
    Corner,
    Center,
}

const SHADINGS: [(&str, Shading); 6] = [
    ("Hori&zontal", Shading::Horizontal),
    ("&Vertical", Shading::Vertical),
    ("Diagonal &up", Shading::DiagonalUp),
    ("Diagonal &down", Shading::DiagonalDown),
    ("&From corner", Shading::Corner),
    ("Fro&m center", Shading::Center),
];

/// Fill Effects, open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Effects {
    pub first: Color,
    pub second: Color,
    pub shading: Shading,
    pub variant: usize,
}

impl Shading {
    /// How many pictures the Variants have.
    fn variants(self) -> usize {
        match self {
            Self::Corner => 4,
            Self::Center => 1,
            _ => 3,
        }
    }

    /// The direction of the `variant`th picture.
    fn kind(self, variant: usize) -> GradientKind {
        let degree = match self {
            Self::Horizontal => 90.,
            Self::Vertical => 0.,
            Self::DiagonalUp => 45.,
            Self::DiagonalDown => 135.,
            Self::Center => {
                return GradientKind::Path {
                    left: 0.5,
                    right: 0.5,
                    top: 0.5,
                    bottom: 0.5,
                };
            }
            Self::Corner => {
                let (across, down) = [(0., 0.), (1., 0.), (0., 1.), (1., 1.)][variant.min(3)];
                return GradientKind::Path {
                    left: across,
                    right: across,
                    top: down,
                    bottom: down,
                };
            }
        };
        GradientKind::Linear {
            degree: if variant == 1 { degree + 180. } else { degree },
        }
    }
}

impl Effects {
    /// The gradient as Excel writes it: the second variant of a line is
    /// turned round, and the third runs to the second colour and back.
    pub(super) fn gradient(&self) -> Gradient {
        let there_and_back =
            self.variant == 2 && !matches!(self.shading, Shading::Corner | Shading::Center);
        Gradient {
            kind: self.shading.kind(self.variant),
            stops: if there_and_back {
                vec![(0., self.first), (0.5, self.second), (1., self.first)]
            } else {
                vec![(0., self.first), (1., self.second)]
            },
        }
    }

    /// What the dialog opens on: the cell's gradient when its pictures
    /// have it, with its colours in any case; else white to the theme's
    /// first accent, across rows, as Excel's opens.
    pub(super) fn of(style: &CellStyle, theme: &[u32]) -> Self {
        let themed = |i: usize| {
            let rgb = theme.get(i).copied();
            Color::themed(i as u8, 0., rgb.unwrap_or(zcel_core::OFFICE_THEME[i]))
        };
        let start = Self {
            first: themed(0),
            second: themed(4),
            shading: Shading::Horizontal,
            variant: 0,
        };
        let Some(gradient) = style.gradient.map(GradientFill::gradient) else {
            return start;
        };
        let (Some(first), Some(second)) = (gradient.stops.first(), gradient.stops.get(1)) else {
            return start;
        };
        let start = Self {
            first: first.1,
            second: second.1,
            ..start
        };
        SHADINGS
            .iter()
            .flat_map(|(_, shading)| (0..shading.variants()).map(|v| (*shading, v)))
            .map(|(shading, variant)| Self {
                shading,
                variant,
                ..start
            })
            .find(|e| e.gradient() == *gradient)
            .unwrap_or(start)
    }
}

impl Workbook {
    pub(super) fn open_fill_effects(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let theme = self.state.book.theme_colors();
        self.edit_format_cells(cx, |d| d.effects = Some(Effects::of(&d.style, &theme)));
        self.dialog_keys.enter_field();
    }

    fn close_fill_effects(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit_format_cells(cx, |d| d.effects = None);
    }

    /// OK: the gradient takes the place of the fill's colours and pattern.
    fn apply_fill_effects(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit_format_cells(cx, |d| {
            if let Some(effects) = d.effects.take() {
                d.background = None;
                d.pattern_color = None;
                d.style.fill = None;
                d.style.fill_pattern = FillPattern::Solid;
                d.style.fill_background = None;
                d.style.gradient = Some(GradientFill::of(&effects.gradient()));
            }
        });
    }

    fn edit_effects(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Effects)) {
        self.edit_format_cells(cx, |d| {
            if let Some(effects) = &mut d.effects {
                f(effects);
            }
        });
    }

    /// How many colours, of which zcel has Excel's two, and which.
    fn fe_colors(e: &Effects, cx: &mut Context<Self>) -> Div {
        let count = dialog::group(
            "Colors",
            [
                super::super::dialog_field::disabled_choice("O&ne color", false),
                dialog::choice("&Two colors", true, cx, |_, _, _| {}),
                super::super::dialog_field::disabled_choice("Pre&set", false),
            ],
        )
        .flex_col()
        .items_start();
        let label = dialog::label("Color &1:");
        let first = Self::fe_color("Color 1", e.first, cx, |e, c| e.first = c);
        let first = stack().child(label).child(first);
        let label = dialog::label("Color &2:");
        let second = Self::fe_color("Color 2", e.second, cx, |e, c| e.second = c);
        let second = stack().child(label).child(second);
        let colors = stack().gap_1p5().child(first).child(second);
        framed("Colors", div().flex().gap_8().child(count).child(colors))
    }

    #[track_caller]
    fn fe_color(
        name: &'static str,
        current: Color,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Effects, Color) + 'static,
    ) -> Stateful<Div> {
        Self::fc_color(name, Some(current), COLOR_W, cx, move |d, color| {
            if let Some(e) = &mut d.effects {
                set(e, color.unwrap_or(Color::BLACK));
            }
        })
    }

    fn fe_shading(e: &Effects, cx: &mut Context<Self>) -> Div {
        let choices = SHADINGS.map(|(label, shading)| {
            dialog::choice(label, e.shading == shading, cx, move |this, _, cx| {
                this.edit_effects(cx, |e| {
                    e.shading = shading;
                    e.variant = 0;
                });
            })
        });
        let styles = dialog::group("Shading styles", choices)
            .flex_col()
            .items_start();
        framed("Shading styles", styles)
    }

    fn fe_variants(e: &Effects, cx: &mut Context<Self>) -> Div {
        let label = dialog::label("V&ariants");
        let pictures = widgets::gallery("Variants", || {
            (0..e.shading.variants())
                .map(|variant| {
                    let name = format!("Variant {}", variant + 1);
                    let picture = gradient_picture(Effects { variant, ..*e }.gradient())
                        .w(px(VARIANT_W))
                        .h(px(VARIANT_H));
                    let chosen = e.variant == variant;
                    widgets::gallery_cell(name, chosen, 2, picture, cx, move |this, _, cx| {
                        this.edit_effects(cx, |e| e.variant = variant);
                    })
                    .p_0p5()
                    .into_any_element()
                })
                .collect()
        })
        .w(px(2. * (VARIANT_W + 6.) + 4.));
        stack().gap_1().child(label).child(pictures)
    }

    /// Fill Effects, over Format Cells.
    pub(super) fn render_fill_effects(
        &self,
        e: &Effects,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = widgets::tab("Gradient", true, cx, |_, _, _| {});
        let strip = widgets::tabs("Fill Effects", [tab]);
        let colors = Self::fe_colors(e, cx);
        let shading = Self::fe_shading(e, cx);
        let variants = Self::fe_variants(e, cx);
        let sample = gradient_picture(e.gradient())
            .w(px(SAMPLE_W))
            .h(px(SAMPLE_H));
        let lower = div()
            .flex()
            .gap_4()
            .child(shading)
            .child(variants)
            .child(stack().justify_end().child("Sample:").child(sample));
        let page = stack().gap_2().child(colors).child(lower);
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_fill_effects),
            dialog::button("Cancel", cx, Self::close_fill_effects),
        ]);
        let top = self.bar_height() + 64.;
        let panel = dialog::panel("Fill Effects", EFFECTS_W, top, window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.format_cells.focus)
            .child(strip)
            .child(widgets::page().p_2p5().child(page))
            .child(buttons)
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_fill_effects(window, cx);
            }));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::modal_backdrop(cx))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Excel's dialog wrote for each shading style and variant.
    #[test]
    fn the_gradients_are_the_ones_excel_writes() {
        let (first, second) = (Color::rgb(0xFF0000), Color::rgb(0x0000FF));
        let of = |shading, variant| {
            Effects {
                first,
                second,
                shading,
                variant,
            }
            .gradient()
        };
        for (shading, degree) in [
            (Shading::Horizontal, 90.),
            (Shading::Vertical, 0.),
            (Shading::DiagonalUp, 45.),
            (Shading::DiagonalDown, 135.),
        ] {
            let [a, b, c] = [0, 1, 2].map(|v| of(shading, v));
            assert_eq!(a.kind, GradientKind::Linear { degree });
            assert_eq!(a.stops, [(0., first), (1., second)]);
            let turned = degree + 180.;
            assert_eq!(b.kind, GradientKind::Linear { degree: turned });
            assert_eq!(b.stops, a.stops);
            assert_eq!(c.kind, a.kind);
            assert_eq!(c.stops, [(0., first), (0.5, second), (1., first)]);
        }
        let corner = |g: Gradient| match g.kind {
            GradientKind::Path {
                left,
                right,
                top,
                bottom,
            } => (left, right, top, bottom),
            _ => panic!("not from a corner"),
        };
        assert_eq!(corner(of(Shading::Corner, 0)), (0., 0., 0., 0.));
        assert_eq!(corner(of(Shading::Corner, 1)), (1., 1., 0., 0.));
        assert_eq!(corner(of(Shading::Corner, 2)), (0., 0., 1., 1.));
        assert_eq!(corner(of(Shading::Corner, 3)), (1., 1., 1., 1.));
        assert_eq!(corner(of(Shading::Center, 0)), (0.5, 0.5, 0.5, 0.5));
    }

    #[test]
    fn the_dialog_opens_on_the_gradient_the_cell_has() {
        let plain = Effects::of(&CellStyle::default(), &[]);
        assert_eq!(plain.first, Color::themed(0, 0., 0xFFFFFF));
        assert_eq!(plain.second.theme(), Some((4, 0.)));
        assert_eq!((plain.shading, plain.variant), (Shading::Horizontal, 0));
        for (_, shading) in SHADINGS {
            for variant in 0..shading.variants() {
                let e = Effects {
                    first: Color::rgb(0x112233),
                    second: Color::rgb(0x445566),
                    shading,
                    variant,
                };
                let style = CellStyle {
                    gradient: Some(GradientFill::of(&e.gradient())),
                    ..CellStyle::default()
                };
                assert_eq!(Effects::of(&style, &[]), e);
            }
        }
    }
}
