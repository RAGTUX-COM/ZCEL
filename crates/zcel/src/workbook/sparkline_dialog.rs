//! The Sparkline Options dialog: a sparkline group's kind, the points it
//! picks out and their colours, its line weight, value axis, date axis,
//! and what it does with empty and hidden cells, as Excel's Sparkline tab
//! sets them. OK gives every group with a sparkline in the selection
//! these options, as one undoable step.

use gpui::{
    Context, Div, FocusHandle, MouseButton, MouseDownEvent, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::{
    AxisBound, Color, EmptyAs, SparklineGroup, SparklineKind, TextBuffer, theme_palette_tints,
};

use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, LINE_H, TabNext, TabPrev, Workbook, colors, dialog, format_cells};
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [SparklineOptions]);

const DIALOG_W: f32 = 480.;
const DIALOG_CONTEXT: &str = "SparklineDialog";
const LABEL_W: f32 = 76.;
const SWATCH: f32 = 16.;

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
    const ALL: [Self; 3] = [Self::Min, Self::Max, Self::Dates];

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
            Self::Series => "Sparkline",
            Self::Negative => "Negative",
            Self::Markers => "Markers",
            Self::High => "High",
            Self::Low => "Low",
            Self::First => "First",
            Self::Last => "Last",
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
        if let Ok(looks) = d.result() {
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
    fn sparkline_field(
        &self,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(d) = self.sparkline_ui.dialog.as_ref() else {
            return div().id("field");
        };
        let active = d.current == field && self.sparkline_ui.focus.is_focused(window);
        let content = if active {
            self.text_view(Surface::Field(TextTarget::Sparkline), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(d.text(field).to_owned()))
        };
        let el = div()
            .flex_1()
            .h(px(LINE_H + 2.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::bg1())
            .border_1()
            .border_color(if active {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.sparkline_ui.focus, cx);
                    let moved = this
                        .sparkline_ui
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.current != field);
                    this.sparkline_dialog_mut(cx, |d| d.focus_field(field));
                    if !moved {
                        this.text_mouse_down(
                            Surface::Field(TextTarget::Sparkline),
                            event,
                            window,
                            cx,
                        );
                    }
                }),
            );
        dialog::field(
            el,
            match field {
                Field::Min => "Minimum",
                Field::Max => "Maximum",
                Field::Dates => "Date range",
            },
            d.text(field),
            false,
            active,
        )
    }

    fn sparkline_row(label: impl Into<SharedString>, content: impl IntoElement) -> Div {
        div()
            .mt_1()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(LABEL_W)).flex_none().child(label.into()))
            .child(content)
    }

    /// The choices for one end of the value axis, with its custom value.
    fn sparkline_bound(
        &self,
        d: &SparklineDialog,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let chosen = if field == Field::Min { d.min } else { d.max };
        let pick = move |kind: BoundKind| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.sparkline_dialog_mut(cx, |d| {
                    if field == Field::Min {
                        d.min = kind;
                    } else {
                        d.max = kind;
                    }
                    if kind == BoundKind::Custom {
                        d.focus_field(field);
                    }
                });
            }
        };
        let options = [
            ("Each its own", BoundKind::Individual),
            ("Same for all", BoundKind::Group),
            ("Custom", BoundKind::Custom),
        ];
        div()
            .flex_1()
            .flex()
            .items_center()
            .gap_1()
            .children(
                options.map(|(label, kind)| dialog::choice(label, chosen == kind, cx, pick(kind))),
            )
            .when(chosen == BoundKind::Custom, |row| {
                row.child(self.sparkline_field(field, window, cx))
            })
    }

    /// The colours: which one is set, and the palette that sets it.
    fn sparkline_colors(&self, d: &SparklineDialog, cx: &mut Context<Self>) -> Div {
        let mut group = d.group.clone();
        let slots = div()
            .mt_1()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(Slot::ALL.map(|slot| {
                let color = slot.of(&mut group).to_rgb();
                dialog::choice(slot.label(), d.slot == slot, cx, move |this, _, cx| {
                    this.sparkline_dialog_mut(cx, |d| d.slot = slot);
                })
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .size(px(10.))
                        .bg(gpui::rgb(color))
                        .border_1()
                        .border_color(colors::stroke1()),
                )
            }));
        let current = *d.slot.of(&mut group);
        let swatch = |color: Color, cx: &mut Context<Self>| {
            div()
                .size(px(SWATCH))
                .radius_medium()
                .bg(gpui::rgb(color.to_rgb()))
                .border_2()
                .border_color(if color == current {
                    colors::stroke_focus()
                } else {
                    colors::stroke_control()
                })
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.sparkline_dialog_mut(cx, |d| d.set_color(color));
                    }),
                )
        };
        let mut palette = div().mt_1().flex().flex_col().gap_1();
        for row_colors in theme_palette(&self.state.book.theme_colors()) {
            let mut row = div().flex().gap_1();
            for color in row_colors {
                row = row.child(swatch(color, cx));
            }
            palette = palette.child(row);
        }
        let mut standard = div().mt_1().flex().gap_1();
        for rgb in format_cells::STANDARD {
            standard = standard.child(swatch(Color::rgb(rgb), cx));
        }
        div().child(slots).child(palette.child(standard))
    }

    /// The Sparkline Options dialog, over a backdrop.
    pub(super) fn render_sparkline_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.sparkline_ui.dialog.as_ref()?;
        let g = &d.group;
        let line = g.kind == SparklineKind::Line;
        let kinds = div().mt_1().flex().gap_1().children(
            [
                ("Line", SparklineKind::Line),
                ("Column", SparklineKind::Column),
                ("Win/Loss", SparklineKind::WinLoss),
            ]
            .map(|(label, kind)| {
                dialog::choice(label, g.kind == kind, cx, move |this, _, cx| {
                    this.sparkline_dialog_mut(cx, |d| d.group.kind = kind);
                })
            }),
        );
        type Flag = fn(&mut SparklineGroup) -> &mut bool;
        let flags: [(&str, bool, Flag); 6] = [
            ("High point", g.high, |g| &mut g.high),
            ("Low point", g.low, |g| &mut g.low),
            ("Negative points", g.negative, |g| &mut g.negative),
            ("First point", g.first, |g| &mut g.first),
            ("Last point", g.last, |g| &mut g.last),
            ("Markers", g.markers, |g| &mut g.markers),
        ];
        let points = div()
            .mt_1()
            .flex()
            .flex_wrap()
            .gap_x_3()
            .gap_y_1()
            .children(
                flags
                    .into_iter()
                    // Only a line has markers.
                    .filter(|(label, ..)| line || *label != "Markers")
                    .map(|(label, on, flag)| {
                        dialog::checkbox(label, on, cx, move |this, _, cx| {
                            this.sparkline_dialog_mut(cx, |d| {
                                let f = flag(&mut d.group);
                                *f = !*f;
                            });
                        })
                    }),
            );
        let weight = g.line_weight.unwrap_or(DEFAULT_WEIGHT);
        let weights = div().flex().gap_1().children(WEIGHTS.map(|(w, label)| {
            dialog::choice(label, weight == w, cx, move |this, _, cx| {
                this.sparkline_dialog_mut(cx, |d| {
                    // The default is left out of the file, as Excel does.
                    d.group.line_weight = (w != DEFAULT_WEIGHT).then_some(w);
                });
            })
        }));
        let empties = div().flex().gap_1().children(
            [
                ("Gaps", EmptyAs::Gap),
                ("Zero", EmptyAs::Zero),
                ("Connect with line", EmptyAs::Span),
            ]
            .into_iter()
            // Only a line can run over a gap.
            .filter(|(_, e)| line || *e != EmptyAs::Span)
            .map(|(label, empty)| {
                dialog::choice(label, g.empty_as == empty, cx, move |this, _, cx| {
                    this.sparkline_dialog_mut(cx, |d| d.group.empty_as = empty);
                })
            }),
        );
        let toggles = div()
            .mt_1()
            .flex()
            .flex_wrap()
            .gap_x_3()
            .gap_y_1()
            .child(dialog::checkbox(
                "Show axis",
                g.show_axis,
                cx,
                |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.group.show_axis ^= true),
            ))
            .child(dialog::checkbox(
                "Plot right to left",
                g.right_to_left,
                cx,
                |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.group.right_to_left ^= true),
            ));
        let hidden = dialog::checkbox(
            "Show data in hidden rows and columns",
            g.show_hidden,
            cx,
            |this, _, cx| this.sparkline_dialog_mut(cx, |d| d.group.show_hidden ^= true),
        );
        let buttons = div().mt_3().flex().justify_end().gap_2().children([
            dialog::button("Cancel", cx, Self::close_sparkline_dialog),
            dialog::button("OK", cx, Self::confirm_sparkline_dialog),
        ]);
        let panel = dialog::panel(
            "Sparkline Options",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.sparkline_ui.focus)
        .child(dialog::title("Sparkline Options"))
        .child(dialog::section("Type"))
        .child(kinds)
        .child(dialog::section("Show"))
        .child(points)
        .child(dialog::section("Colours"))
        .child(self.sparkline_colors(d, cx))
        .when(line, |p| {
            p.child(Self::sparkline_row("Line weight", weights))
        })
        .child(dialog::section("Vertical axis"))
        .child(Self::sparkline_row(
            "Minimum",
            self.sparkline_bound(d, Field::Min, window, cx),
        ))
        .child(Self::sparkline_row(
            "Maximum",
            self.sparkline_bound(d, Field::Max, window, cx),
        ))
        .child(toggles)
        .child(dialog::section("Dates"))
        .child(Self::sparkline_row(
            "Date range",
            self.sparkline_field(Field::Dates, window, cx),
        ))
        .child(
            div()
                .mt_1()
                .text_color(colors::fg3())
                .child("Cells holding a date for each value; leave empty to space points evenly."),
        )
        .child(dialog::section("Empty and hidden cells"))
        .child(Self::sparkline_row("Empty cells", empties))
        .child(div().mt_1().child(hidden))
        .children(d.error.clone().map(|e| {
            div()
                .mt_1()
                .text_color(colors::danger_fg())
                .child(SharedString::from(e))
        }))
        .child(buttons)
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.confirm_sparkline_dialog(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_sparkline_dialog(window, cx);
        }))
        .on_action(cx.listener(|this, _: &TabNext, _, cx| {
            this.sparkline_dialog_mut(cx, |d| d.focus_field(d.next_field(true)));
        }))
        .on_action(cx.listener(|this, _: &TabPrev, _, cx| {
            this.sparkline_dialog_mut(cx, |d| d.focus_field(d.next_field(false)));
        }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_sparkline_dialog))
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

impl SparklineDialog {
    /// The field Tab (or Shift+Tab, going back) moves to: the fields
    /// shown, the custom bounds only when picked.
    fn next_field(&self, forward: bool) -> Field {
        let shown: Vec<Field> = Field::ALL
            .into_iter()
            .filter(|f| match f {
                Field::Min => self.min == BoundKind::Custom,
                Field::Max => self.max == BoundKind::Custom,
                Field::Dates => true,
            })
            .collect();
        let at = shown.iter().position(|f| *f == self.current).unwrap_or(0);
        let n = shown.len();
        shown[if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        }]
    }
}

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

        // Tab passes over the bounds not typed.
        assert_eq!(d.next_field(true), Field::Dates);
        d.focus_field(Field::Dates);
        assert_eq!(d.next_field(true), Field::Min);
        d.min = BoundKind::Group;
        assert_eq!(d.next_field(true), Field::Dates);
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
}
