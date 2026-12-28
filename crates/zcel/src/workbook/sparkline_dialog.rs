//! The Sparkline Options dialog: a sparkline group's kind, the points it
//! picks out and their colours, its line weight, value axis, date axis,
//! and what it does with empty and hidden cells, as Excel's Sparkline tab
//! sets them. OK gives every group with a sparkline in the selection
//! these options, as one undoable step.

use gpui::{
    Context, Div, FocusHandle, ScrollHandle, SharedString, Stateful, Window, actions, div,
    prelude::*, px,
};
use zcel_core::{
    AxisBound, Color, EmptyAs, SparklineGroup, SparklineKind, TextBuffer, theme_palette_tints,
};

use super::dialog_field::{column, disabled_choice, error_line, heading, row};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog, format_cells, widgets};
use crate::state::BoxStyle;

actions!(zcel, [SparklineOptions]);

const DIALOG_W: f32 = 480.;
const DIALOG_CONTEXT: &str = "SparklineDialog";
const LABEL_W: f32 = 76.;
/// The combo boxes of the axis' ends, the colours and the weight.
const BOUND_W: f32 = 210.;
/// Excel's palette is ten colours wide.
const PALETTE_COLUMNS: usize = 10;

/// Line weights offered, in points, as Excel's Weight menu has them.
const WEIGHTS: [(f32, &str); 7] = [
    (0.25, "\u{bc}"),
    (0.5, "\u{bd}"),
    (0.75, "\u{be}"),
    (1., "1"),
    (1.5, "1\u{bd}"),
    (2.25, "2\u{bc}"),
    (3., "3"),
];
/// The line weight a group has when its file gives none.
const DEFAULT_WEIGHT: f32 = 0.75;

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Min,
    Max,
    Dates,
}

impl Field {
    fn index(self) -> usize {
        self as usize
    }
}

/// One of a group's eight colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    Series,
    Negative,
    Markers,
    High,
    Low,
    First,
    Last,
    Axis,
}

impl Slot {
    const ALL: [Self; 8] = [
        Self::Series,
        Self::Negative,
        Self::Markers,
        Self::High,
        Self::Low,
        Self::First,
        Self::Last,
        Self::Axis,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Series => "Sparkline Color",
            Self::Negative => "Negative Points",
            Self::Markers => "Markers",
            Self::High => "High Point",
            Self::Low => "Low Point",
            Self::First => "First Point",
            Self::Last => "Last Point",
            Self::Axis => "Axis",
        }
    }

    fn of(self, group: &mut SparklineGroup) -> &mut Color {
        let c = &mut group.colors;
        match self {
            Self::Series => &mut c.series,
            Self::Negative => &mut c.negative,
            Self::Markers => &mut c.markers,
            Self::High => &mut c.high,
            Self::Low => &mut c.low,
            Self::First => &mut c.first,
            Self::Last => &mut c.last,
            Self::Axis => &mut c.axis,
        }
    }
}

/// Where an end of the value axis comes from, as the dialog offers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoundKind {
    Individual,
    Group,
    Custom,
}

fn bound_kind(bound: AxisBound) -> BoundKind {
    match bound {
        AxisBound::Individual => BoundKind::Individual,
        AxisBound::Group => BoundKind::Group,
        AxisBound::Custom(_) => BoundKind::Custom,
    }
}

pub(super) struct SparklineDialog {
    /// The options as picked so far; the text fields go in on OK.
    group: SparklineGroup,
    min: BoundKind,
    max: BoundKind,
    /// The colour the palette sets.
    slot: Slot,
    /// Each field's text; the one being typed in is in `buffer`.
    fields: [String; 3],
    current: Field,
    buffer: TextBuffer,
    error: Option<String>,
    /// Where the dialog's body is scrolled to.
    scroll: ScrollHandle,
}

impl SparklineDialog {
    pub(super) fn new(group: SparklineGroup) -> Self {
        let custom = |b: AxisBound| match b {
            AxisBound::Custom(v) => v.to_string(),
            _ => String::new(),
        };
        let fields = [
            custom(group.min),
            custom(group.max),
            group.date_axis.clone().unwrap_or_default(),
        ];
        Self {
            min: bound_kind(group.min),
            max: bound_kind(group.max),
            slot: Slot::Series,
            buffer: TextBuffer::new(fields[0].clone()),
            fields,
            current: Field::Min,
            error: None,
            scroll: ScrollHandle::new(),
            group: SparklineGroup {
                sparklines: Vec::new(),
                ..group
            },
        }
    }

    /// Moves typing to `field`, keeping what was typed in the last.
    fn focus_field(&mut self, field: Field) {
        if field == self.current {
            return;
        }
        self.fields[self.current.index()] = self.buffer.text().to_owned();
        self.current = field;
        self.buffer = TextBuffer::new(self.fields[field.index()].clone());
        self.buffer.select_all();
    }

    fn text(&self, field: Field) -> &str {
        if field == self.current {
            self.buffer.text()
        } else {
            &self.fields[field.index()]
        }
    }

    fn set_color(&mut self, color: Color) {
        *self.slot.of(&mut self.group) = color;
    }

    /// The options with the fields put in, or what is wrong with one.
    /// The group comes without sparklines.
    pub(super) fn result(&self) -> Result<SparklineGroup, String> {
        let bound = |kind: BoundKind, field: Field, end: &str| match kind {
            BoundKind::Individual => Ok(AxisBound::Individual),
            BoundKind::Group => Ok(AxisBound::Group),
            BoundKind::Custom => {
                let text = self.text(field).trim();
                text.parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(AxisBound::Custom)
                    .ok_or_else(|| {
                        format!("Type a number for the axis {end}, not \u{201c}{text}\u{201d}")
                    })
            }
        };
        let mut group = self.group.clone();
        group.min = bound(self.min, Field::Min, "minimum")?;
        group.max = bound(self.max, Field::Max, "maximum")?;
        if let (AxisBound::Custom(lo), AxisBound::Custom(hi)) = (group.min, group.max)
            && lo > hi
        {
            return Err("The axis minimum must not be more than its maximum".to_owned());
        }
        let dates = self
            .text(Field::Dates)
            .trim()
            .trim_start_matches('=')
            .trim();
        group.date_axis = (!dates.is_empty()).then(|| dates.to_owned());
        Ok(group)
    }
}

pub(super) struct SparklineUi {
    dialog: Option<SparklineDialog>,
    /// The Edit Sparklines dialog.
    pub(super) edit: Option<super::sparkline_edit::EditDialog>,
    /// The style gallery is open, and the style the pointer is over.
    pub(super) styles: Option<Option<usize>>,
    pub(super) focus: FocusHandle,
}

impl SparklineUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            edit: None,
            styles: None,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some() || self.edit.is_some() || self.styles.is_some()
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match &mut self.edit {
            Some(e) => Some(e.buffer()),
            None => self.dialog.as_mut().map(|d| &mut d.buffer),
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match &self.edit {
            Some(e) => Some(e.buffer_ref()),
            None => self.dialog.as_ref().map(|d| &d.buffer),
        }
    }
}

impl Workbook {
    pub(super) fn sparkline_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SparklineOptions, window, cx| {
            this.open_sparkline_dialog(window, cx);
        }))
    }

    /// Opens the Sparkline Options dialog on the selected sparklines.
    fn open_sparkline_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let Some(group) = self.state.selected_sparkline_group() else {
            self.notice = Some(Notice::error("Select a cell with a sparkline first"));
            cx.notify();
            return;
        };
        let mut group = group;
        group.date_axis = (group.date_axis).map(|dates| self.state.shown_reference(&dates));
        self.sparkline_ui.dialog = Some(SparklineDialog::new(group));
        window.focus(&self.sparkline_ui.focus, cx);
        cx.notify();
    }

    fn close_sparkline_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sparkline_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_sparkline_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.sparkline_ui.dialog.as_ref() else {
            return;
        };
        let mut outcome = d.result().map(|_| ());
        if let Ok(mut looks) = d.result() {
            looks.date_axis = (looks.date_axis).map(|dates| self.state.typed_range(&dates));
            self.apply(cx, |s| outcome = s.set_sparkline_looks(&looks).map(|_| ()));
        }
        match outcome {
            Ok(()) => self.close_sparkline_dialog(window, cx),
            Err(e) => self.sparkline_dialog_mut(cx, |d| d.error = Some(e)),
        }
    }

    fn sparkline_dialog_mut(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut SparklineDialog),
    ) {
        if let Some(d) = &mut self.sparkline_ui.dialog {
            d.error = None;
            f(d);
        }
        cx.notify();
    }

    /// A text field of the dialog: the one being typed in shows its caret.
    #[track_caller]
    fn sparkline_field(
        &self,
        field: Field,
        d: &SparklineDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.dialog_ref_field(
            TextTarget::Sparkline,
            match field {
                Field::Min => "Minimum value",
                Field::Max => "Maximum value",
                Field::Dates => "Date range",
            },
            d.text(field),
            d.current == field,
            (field == Field::Dates).then_some(BoxStyle::CELLS),
            window,
            cx,
            move |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.focus_field(field)),
        )
    }

    /// One end of the value axis: Excel's three choices of its Axis menu
    /// in a combo box, and the custom value's field beside it.
    fn sparkline_bound(
        &self,
        d: &SparklineDialog,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const KINDS: [BoundKind; 3] = [BoundKind::Individual, BoundKind::Group, BoundKind::Custom];
        let chosen = if field == Field::Min { d.min } else { d.max };
        let (label, name) = if field == Field::Min {
            ("Mi&nimum:", "Minimum")
        } else {
            ("Ma&ximum:", "Maximum")
        };
        let options: [SharedString; 3] = [
            "Automatic for Each Sparkline".into(),
            "Same for All Sparklines".into(),
            "Custom Value".into(),
        ];
        let at = KINDS.iter().position(|k| *k == chosen);
        let label = dialog::label(label).w(px(LABEL_W));
        let combo = div().id(name).child(widgets::combo(
            name,
            &options,
            at,
            &[],
            BOUND_W,
            cx,
            move |this, at, _, cx| {
                this.sparkline_dialog_mut(cx, |d| {
                    let kind = KINDS[at];
                    if field == Field::Min {
                        d.min = kind;
                    } else {
                        d.max = kind;
                    }
                    if kind == BoundKind::Custom {
                        d.focus_field(field);
                    }
                });
            },
        ));
        let value = (chosen == BoundKind::Custom).then(|| {
            div()
                .id(("sparkline-bound", field.index()))
                .flex_1()
                .child(self.sparkline_field(field, d, window, cx))
        });
        row().child(label).child(combo).children(value)
    }

    /// The colours: which one is set, in a combo box with Excel's names
    /// for them, and the palette that sets it.
    fn sparkline_colors(&self, d: &SparklineDialog, cx: &mut Context<Self>) -> Div {
        let mut group = d.group.clone();
        let names: Vec<SharedString> = Slot::ALL.iter().map(|s| s.label().into()).collect();
        let at = Slot::ALL.iter().position(|s| *s == d.slot);
        let label = dialog::label("&Color of:").w(px(LABEL_W));
        let slot = widgets::combo(
            "Color of",
            &names,
            at,
            &[],
            BOUND_W,
            cx,
            |this, at, _, cx| {
                this.sparkline_dialog_mut(cx, |d| d.slot = Slot::ALL[at]);
            },
        );
        let current = *d.slot.of(&mut group);
        let mut all: Vec<Color> = theme_palette(&self.state.book.theme_colors())
            .into_iter()
            .flatten()
            .collect();
        all.extend(format_cells::STANDARD.map(Color::rgb));
        let palette = widgets::swatches("Colors", PALETTE_COLUMNS, || {
            all.into_iter()
                .enumerate()
                .map(|(i, color)| {
                    let rgb = color.to_rgb();
                    div().id(("sparkline-color", i)).child(widgets::swatch(
                        format!("#{rgb:06X}"),
                        Some(gpui::rgb(rgb)),
                        color == current,
                        PALETTE_COLUMNS,
                        cx,
                        move |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.set_color(color)),
                    ))
                })
                .collect()
        });
        column()
            .gap_1()
            .child(row().child(label).child(slot))
            .child(div().pl(px(LABEL_W + 8.)).child(palette))
    }

    /// The Sparkline Options dialog, over a backdrop: what Excel spreads
    /// over its Sparkline tab (Type, Show, the colours, Axis) and its
    /// Hidden and Empty Cell Settings and Sparkline Date Range dialogs,
    /// with their words.
    pub(super) fn render_sparkline_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.sparkline_ui.dialog.as_ref()?;
        let g = &d.group;
        let line = g.kind == SparklineKind::Line;
        // What the window leaves the body under the title row and over
        // the buttons, as Edit Chart has it.
        let top = self.bar_height() + 24.;
        let room = (f32::from(window.viewport_size().height) - top - 110.).max(160.);
        // The controls are made in the order they are drawn, which is the
        // order Tab takes them in.
        // They are the body, which scrolls where the window is too short
        // for all of it: a control the keys reach is scrolled into view.
        let parts = dialog::scrolled(&d.scroll, || {
            let kinds = dialog::group(
                "Type",
                [
                    ("&Line", SparklineKind::Line),
                    ("C&olumn", SparklineKind::Column),
                    ("&Win/Loss", SparklineKind::WinLoss),
                ]
                .map(|(label, kind)| {
                    dialog::choice(label, g.kind == kind, cx, move |this, _, cx| {
                        this.sparkline_dialog_mut(cx, |d| d.group.kind = kind);
                    })
                }),
            );
            type Flag = fn(&mut SparklineGroup) -> &mut bool;
            let flags: [(&str, bool, Flag); 6] = [
                ("High Point", g.high, |g| &mut g.high),
                ("Low Point", g.low, |g| &mut g.low),
                ("Negative Points", g.negative, |g| &mut g.negative),
                ("First Point", g.first, |g| &mut g.first),
                ("Last Point", g.last, |g| &mut g.last),
                ("Markers", g.markers, |g| &mut g.markers),
            ];
            // Excel's Show group: two columns of three. Only a line has
            // markers, and Excel greys the box for the others.
            let points = div()
                .h(px(3. * 24.))
                .flex()
                .flex_col()
                .flex_wrap()
                .items_start()
                .gap_x_4()
                .children(flags.into_iter().map(|(label, on, flag)| {
                    let cell = if line || label != "Markers" {
                        dialog::checkbox(label, on, cx, move |this, _, cx| {
                            this.sparkline_dialog_mut(cx, |d| {
                                let f = flag(&mut d.group);
                                *f = !*f;
                            });
                        })
                    } else {
                        dialog::disabled_checkbox(label, on)
                    };
                    cell.h(px(24.)).w(px(150.))
                }));
            let colours = self.sparkline_colors(d, cx);
            let weight = g.line_weight.unwrap_or(DEFAULT_WEIGHT);
            let weight_names: Vec<SharedString> =
                WEIGHTS.iter().map(|(_, n)| (*n).into()).collect();
            let weight_at = WEIGHTS.iter().position(|(w, _)| *w == weight);
            let weight_row = if line {
                let label = dialog::label("Wei&ght:").w(px(LABEL_W));
                let combo = widgets::combo(
                    "Weight",
                    &weight_names,
                    weight_at,
                    &[],
                    BOUND_W,
                    cx,
                    |this, at, _, cx| {
                        this.sparkline_dialog_mut(cx, |d| {
                            let w = WEIGHTS[at].0;
                            // The default is left out of the file, as Excel
                            // does.
                            d.group.line_weight = (w != DEFAULT_WEIGHT).then_some(w);
                        });
                    },
                );
                row().child(label).child(combo)
            } else {
                let value = weight_at.map_or("", |at| WEIGHTS[at].1);
                row()
                    .child(widgets::disabled_label("Wei&ght:").w(px(LABEL_W)))
                    .child(widgets::disabled_combo("Weight", value, BOUND_W))
            };
            let minimum = self.sparkline_bound(d, Field::Min, window, cx);
            let maximum = self.sparkline_bound(d, Field::Max, window, cx);
            let toggles = row()
                .gap_4()
                .child(dialog::checkbox(
                    "&Show Axis",
                    g.show_axis,
                    cx,
                    |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.group.show_axis ^= true),
                ))
                .child(dialog::checkbox(
                    "&Plot Data Right-to-Left",
                    g.right_to_left,
                    cx,
                    |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.group.right_to_left ^= true),
                ));
            let dates_label = dialog::label(
                "Select the &range that contains the date values for the Sparkline data",
            );
            let dates = self.sparkline_field(Field::Dates, d, window, cx);
            // Only a line can run over a gap.
            let empties = dialog::group(
                "Show empty cells as",
                [
                    ("&Gaps", EmptyAs::Gap),
                    ("&Zero", EmptyAs::Zero),
                    ("Connect &data points with line", EmptyAs::Span),
                ]
                .map(|(label, empty)| {
                    if line || empty != EmptyAs::Span {
                        dialog::choice(label, g.empty_as == empty, cx, move |this, _, cx| {
                            this.sparkline_dialog_mut(cx, |d| d.group.empty_as = empty);
                        })
                    } else {
                        disabled_choice(label, false)
                    }
                }),
            )
            .flex_col()
            .items_start()
            .gap_0p5();
            let hidden = dialog::checkbox(
                "Show data in &hidden rows and columns",
                g.show_hidden,
                cx,
                |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.group.show_hidden ^= true),
            );
            (
                kinds,
                points,
                colours,
                weight_row,
                minimum,
                maximum,
                toggles,
                dates_label,
                dates,
                empties,
                hidden,
            )
        });
        let (
            kinds,
            points,
            colours,
            weight_row,
            minimum,
            maximum,
            toggles,
            dates_label,
            dates,
            empties,
            hidden,
        ) = parts;
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::confirm_sparkline_dialog),
            dialog::button("Cancel", cx, Self::close_sparkline_dialog),
        ]);
        let panel = dialog::panel(
            "Sparkline Options",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.sparkline_ui.focus)
        .child(
            column()
                .id("sparkline-body")
                .max_h(px(room))
                .overflow_y_scroll()
                .track_scroll(&d.scroll)
                .gap_1()
                .child(heading("Type"))
                .child(div().pl_2().child(kinds))
                .child(heading("Show"))
                .child(div().pl_2().child(points))
                .child(heading("Style"))
                .child(div().pl_2().child(colours))
                .child(div().pl_2().child(weight_row))
                .child(heading("Axis"))
                .child(div().pl_2().child(minimum))
                .child(div().pl_2().child(maximum))
                .child(div().pl_2().child(toggles))
                .child(div().pl_2().child(dates_label))
                .child(div().pl_2().child(dates))
                .child(heading("Hidden and Empty Cell Settings"))
                .child(
                    row()
                        .pl_2()
                        .items_start()
                        .child(div().w(px(LABEL_W + 60.)).child("Show empty cells as"))
                        .child(empties),
                )
                .child(div().pl_2().flex().child(hidden)),
        )
        .children(error_line(d.error.as_deref()))
        .child(buttons)
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.confirm_sparkline_dialog(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_sparkline_dialog(window, cx);
        }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::Sparkline, cx)),
        )
    }
}

/// Excel's theme colour palette in the theme `theme`: the ten theme
/// colours across, then five rows of their shades, as theme colours
/// with the tints Excel writes.
pub(super) fn theme_palette(theme: &[u32]) -> Vec<[Color; 10]> {
    let base = |i: usize| theme.get(i).copied().unwrap_or(zcel_core::OFFICE_THEME[i]);
    (0..6)
        .map(|row| {
            std::array::from_fn(|i| {
                let tint = if row == 0 {
                    0.
                } else {
                    theme_palette_tints(i as u8)[row - 1]
                };
                Color::themed(i as u8, tint, zcel_core::style::tint_rgb(base(i), tint))
            })
        })
        .collect()
}

impl SparklineDialog {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_shows_a_groups_options_and_hands_back_the_ones_picked() {
        let mut group = SparklineGroup::new(SparklineKind::Column);
        group.max = AxisBound::Custom(12.5);
        group.min = AxisBound::Group;
        group.date_axis = Some("Data!A1:E1".to_owned());
        group.sparklines.push(zcel_core::Sparkline {
            at: zcel_core::CellRef::new(0, 5),
            formula: "Data!A2:E2".to_owned(),
        });
        let mut d = SparklineDialog::new(group.clone());
        assert_eq!(d.fields, ["", "12.5", "Data!A1:E1"]);
        let mut unchanged = group.clone();
        unchanged.sparklines.clear();
        assert_eq!(d.result(), Ok(unchanged));

        // Picked: a line, its high point green, a custom minimum typed,
        // and the dates taken away.
        d.group.kind = SparklineKind::Line;
        d.group.high = true;
        d.slot = Slot::High;
        d.set_color(Color::rgb(0x00B050));
        d.min = BoundKind::Custom;
        d.focus_field(Field::Min);
        d.buffer = TextBuffer::new("-5".to_owned());
        d.focus_field(Field::Dates);
        d.buffer = TextBuffer::new(String::new());
        let result = d.result().unwrap();
        assert_eq!(result.kind, SparklineKind::Line);
        assert!(result.high);
        assert_eq!(result.colors.high.to_rgb(), 0x00B050);
        assert_eq!(result.colors.series, group.colors.series);
        assert_eq!(result.min, AxisBound::Custom(-5.));
        assert_eq!(result.max, AxisBound::Custom(12.5));
        assert_eq!(result.date_axis, None);

        // A date range typed with its = is kept without it.
        d.buffer = TextBuffer::new("=Data!$A$1:$E$1".to_owned());
        assert_eq!(
            d.result().unwrap().date_axis.as_deref(),
            Some("Data!$A$1:$E$1")
        );

        // What is wrong is said.
        d.focus_field(Field::Min);
        d.buffer = TextBuffer::new("low".to_owned());
        assert!(d.result().unwrap_err().contains("minimum"));
        d.buffer = TextBuffer::new("20".to_owned());
        assert!(d.result().unwrap_err().contains("not be more"));
        d.max = BoundKind::Individual;
        assert_eq!(d.result().unwrap().max, AxisBound::Individual);
    }

    #[test]
    fn the_palette_offers_theme_colours_with_the_tints_excel_writes() {
        let palette = theme_palette(&zcel_core::OFFICE_THEME);
        assert_eq!(palette.len(), 6);
        // The theme's ten colours across the top, untinted.
        assert_eq!(palette[0][4].theme(), Some((4, 0.)));
        assert_eq!(palette[0][4].to_rgb(), 0x4472C4);
        // Accent 1, lighter 80%, as Excel names it; white darkens.
        let (index, tint) = palette[1][4].theme().unwrap();
        assert_eq!(index, 4);
        assert!((tint - 0.799982).abs() < 1e-6);
        assert!(palette[1][0].theme().unwrap().1 < 0.);
        assert!(palette[5][1].theme().unwrap().1 > 0., "black lightens");
        // Another theme, other colours.
        let mut theme = zcel_core::OFFICE_THEME;
        theme[4] = 0x112233;
        assert_eq!(theme_palette(&theme)[0][4].to_rgb(), 0x112233);
    }
    #[gpui::test]
    fn the_body_scrolls_in_a_short_window_and_the_keys_scroll_it(cx: &mut gpui::TestAppContext) {
        use zcel_core::{Book, CellRef};

        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        // Too short for the whole dialog, whose buttons stay in view.
        vcx.simulate_resize(gpui::size(px(900.), px(480.)));
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        wb.update(vcx, |wb, _| {
            wb.state.select(at("B2"), false);
            wb.state.select(at("D3"), true);
            wb.state.insert_sparklines(SparklineKind::Line).unwrap();
            wb.state.select(at("E2"), false);
        });
        vcx.dispatch_action(SparklineOptions);
        vcx.run_until_parked();
        let scrolled = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let scroll = &wb.sparkline_ui.dialog.as_ref().unwrap().scroll;
                (scroll.offset().y, scroll.max_offset().y)
            })
        };
        let (top, most) = scrolled(vcx);
        assert_eq!(top, px(0.));
        assert!(most > px(0.), "the body scrolls");
        // Alt+H ticks the last box of the body, at its foot.
        vcx.simulate_keystrokes("alt-h");
        vcx.run_until_parked();
        let (y, _) = scrolled(vcx);
        assert!(y < px(0.) && y >= -most, "{y:?} of {most:?}");
    }
}
