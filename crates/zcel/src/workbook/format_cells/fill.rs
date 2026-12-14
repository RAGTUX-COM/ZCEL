//! The Fill page of Format Cells.

use super::*;

const PALETTE_W: f32 = 10. * (controls::SWATCH + controls::SWATCH_GAP) - controls::SWATCH_GAP;
const PATTERN_W: f32 = 182.;
const FILL_SAMPLE_H: f32 = 54.;
/// The Fill page's patterns, by Excel's names and in its order.
const PATTERNS: [(FillPattern, &str); 18] = [
    (FillPattern::Solid, "Solid"),
    (FillPattern::DarkGray, "75% Gray"),
    (FillPattern::MediumGray, "50% Gray"),
    (FillPattern::LightGray, "25% Gray"),
    (FillPattern::Gray125, "12.5% Gray"),
    (FillPattern::Gray0625, "6.25% Gray"),
    (FillPattern::DarkHorizontal, "Horizontal Stripe"),
    (FillPattern::DarkVertical, "Vertical Stripe"),
    (FillPattern::DarkDown, "Reverse Diagonal Stripe"),
    (FillPattern::DarkUp, "Diagonal Stripe"),
    (FillPattern::DarkGrid, "Diagonal Crosshatch"),
    (FillPattern::DarkTrellis, "Thick Diagonal Crosshatch"),
    (FillPattern::LightHorizontal, "Thin Horizontal Stripe"),
    (FillPattern::LightVertical, "Thin Vertical Stripe"),
    (FillPattern::LightDown, "Thin Reverse Diagonal Stripe"),
    (FillPattern::LightUp, "Thin Diagonal Stripe"),
    (FillPattern::LightGrid, "Thin Horizontal Crosshatch"),
    (FillPattern::LightTrellis, "Thin Diagonal Crosshatch"),
];

impl FormatDialog {
    /// Gives the fill the background colour `color`.
    pub(super) fn set_background(&mut self, color: Option<Color>) {
        self.background = color;
        self.fill();
    }

    /// Makes the style's fill of the Fill page's colours and pattern, in
    /// a gradient's place: a solid fill is the background colour; a
    /// pattern is drawn in the pattern colour (black when automatic) over
    /// the background.
    fn fill(&mut self) {
        self.style.gradient = None;
        match self.style.fill_pattern {
            FillPattern::Solid => {
                self.style.fill = self.background;
                self.style.fill_background = None;
            }
            _ => {
                self.style.fill = Some(self.pattern_color.unwrap_or(Color::BLACK));
                self.style.fill_background = self.background;
            }
        }
    }
}

impl Workbook {
    pub(super) fn fc_fill_page(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let background = Self::fc_background(d, cx);
        let pattern = Self::fc_pattern(d, cx);
        stack()
            .gap_2()
            .child(div().flex().gap_8().child(background).child(pattern))
            .child(framed("Sample", fill_sample(&d.style).h(px(FILL_SAMPLE_H))))
    }

    /// The background's colours, and the buttons to others.
    fn fc_background(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let background = d.background;
        // Made before the label, whose key is the palette's.
        let none = background.is_none() && d.style.gradient.is_none();
        let no_color = widgets::toggle("No Color", none, "No Color", cx, |this, _, cx| {
            this.edit_format_cells(cx, |d| d.set_background(None));
        })
        .w(px(PALETTE_W));
        let label = dialog::label("Background &Color:");
        let swatches = widgets::swatches("Background Color", 10, || {
            palette()
                .into_iter()
                .map(|(name, rgb)| {
                    let chosen = background.is_some_and(|c| c.to_rgb() == rgb);
                    let fill = Some(gpui::rgb(rgb));
                    widgets::swatch(name, fill, chosen, 10, cx, move |this, _, cx| {
                        this.edit_format_cells(cx, |d| d.set_background(Some(Color::rgb(rgb))));
                    })
                })
                .collect()
        });
        // A rule's format keeps no gradient (docs/limitations.md).
        let effects = if d.purpose == Purpose::Conditional {
            dialog::disabled_button("F&ill Effects\u{2026}")
        } else {
            dialog::button("F&ill Effects\u{2026}", cx, Self::open_fill_effects)
        };
        let more = dialog::button("&More Colors\u{2026}", cx, |this, window, cx| {
            let dialog = this.format_cells.dialog.as_ref();
            let current = dialog.and_then(|d| d.background);
            let done = |this: &mut Self, color, _: &mut Window, cx: &mut Context<Self>| {
                this.edit_format_cells(cx, |d| d.set_background(Some(color)));
            };
            this.open_more_colors(current, done, window, cx);
        });
        stack()
            .gap_1()
            .child(label)
            .child(no_color)
            .child(swatches)
            .child(row().mt_1().child(effects).child(more))
    }

    fn fc_pattern(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let label = dialog::label("P&attern Color:");
        let color = Self::fc_color(
            "Pattern Color",
            d.pattern_color,
            PATTERN_W,
            cx,
            |d, color| {
                d.pattern_color = color;
                d.fill();
            },
        );
        let color = stack().child(label).child(color);
        let at = PATTERNS
            .iter()
            .position(|(p, _)| *p == d.style.fill_pattern);
        let label = dialog::label("&Pattern Style:");
        let pattern = Self::fc_combo(
            "Pattern Style",
            &PATTERNS.map(|(_, name)| name),
            at,
            &[],
            PATTERN_W,
            cx,
            |d, i| {
                d.style.fill_pattern = PATTERNS[i].0;
                d.fill();
            },
        );
        stack()
            .gap_1p5()
            .child(color)
            .child(stack().child(label).child(pattern))
    }
}

/// A box filled as a cell of `style` is.
fn fill_sample(style: &CellStyle) -> Div {
    let el = div();
    match style.gradient {
        Some(fill) => el.child(gradient_picture(fill.gradient().clone()).size_full()),
        None => el.when_some(style.shown_fill(), |el, c| {
            el.bg(super::super::styling::color(c))
        }),
    }
}

/// A picture of `gradient`.
pub(super) fn gradient_picture(gradient: zcel_core::Gradient) -> gpui::Canvas<()> {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            super::super::styling::paint_gradient(&gradient, bounds, window);
        },
    )
}
