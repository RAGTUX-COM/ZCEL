//! The New Formatting Rule dialog as it is drawn and pressed: the list of
//! rule types, the description of the type selected, the preview, and
//! Negative Value and Axis Settings over it. The measures are Excel's
//! dialog's at 100%.

use std::rc::Rc;

use gpui::{
    Context, Div, ElementId, SharedString, Stateful, Window, div, linear_color_stop,
    linear_gradient, prelude::*, px, rgb,
};
use zcel_core::{
    BarAxis, BarDirection, CellStyle, Color, DataBar, IconStyle, Rule, TextBuffer, ThresholdKind,
};

use super::super::graded::{self, Graded, Slot};
use super::super::icon_glyph;
use super::{
    AVERAGES, BAR, COMPARISONS, Contain, Field, PERIODS, RuleDialog, RuleType, SCALE_MIDDLE, Style,
    TEXT_MATCHES,
};
use crate::state::{BoxStyle, Writing};
use crate::workbook::dialog_field::{disabled_field, error_line};
use crate::workbook::format_cells::palette;
use crate::workbook::styling::{color, styled_text};
use crate::workbook::text_input::TextTarget;
use crate::workbook::tokens::TokenStyle;
use crate::workbook::{Cancel, Confirm, Workbook, colors, dialog, widgets};

/// The dialog on a rule that formats cells, and on one that draws a
/// scale, a bar or icons, which Excel makes narrower.
const DIALOG_W: f32 = 591.;
const GRADED_W: f32 = 513.;
/// The list of rule types and a row of it.
const LIST_H: f32 = 154.;
const TYPE_H: f32 = 25.;
/// The preview of a format, and of a scale or a bar.
const PREVIEW: (f32, f32) = (428., 40.);
const GRADED_PREVIEW_H: f32 = 25.;
/// The label column of a scale's or a bar's rows, and a column of them.
const LABEL_W: f32 = 40.;
const POINT_W: f32 = 192.;
const NEGATIVE_W: f32 = 390.;
const COLOR_W: f32 = 120.;
/// A combo box or a colour of Bar Appearance, four to the row.
const APPEARANCE_W: f32 = 104.;
const DIALOG_CONTEXT: &str = "RuleDialog";

/// A scale's or a bar's colours by what Excel's dialog starts each with,
/// which "Automatic" of its list picks.
fn automatic(slot: Slot, points: usize) -> u32 {
    match slot {
        Slot::Point(0) if points > 2 => 0xF8696B,
        Slot::Point(0) => super::SCALE_LOW,
        Slot::Point(1) if points > 2 => SCALE_MIDDLE,
        Slot::Point(_) if points > 2 => 0x63BE7B,
        Slot::Point(_) => super::SCALE_HIGH,
        Slot::BarFill | Slot::BarBorder => BAR,
        Slot::NegativeFill | Slot::NegativeBorder => 0xFF0000,
        Slot::Axis => 0x000000,
    }
}

/// How Excel's dialog names a bar's direction.
const DIRECTIONS: [(BarDirection, &str); 3] = [
    (BarDirection::Context, "Context"),
    (BarDirection::LeftToRight, "Left-to-Right"),
    (BarDirection::RightToLeft, "Right-to-Left"),
];

/// What the disabled value box of a threshold that takes no value says.
fn no_value(kind: ThresholdKind) -> &'static str {
    match kind {
        ThresholdKind::Min => "(Lowest value)",
        ThresholdKind::Max => "(Highest value)",
        _ => "(Automatic)",
    }
}

/// A label over or beside what it names, kept from stretching.
fn word(text: &'static str) -> Div {
    div().flex_none().whitespace_nowrap().child(text)
}

fn line() -> Div {
    div().flex().items_center().gap_2()
}

impl Workbook {
    /// Opens the dialog on a new rule for the selection: New Rule, or
    /// More Rules of one of the lists.
    pub(in crate::workbook::conditional) fn new_rule_dialog(
        &mut self,
        kind: RuleType,
        style: Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut d = RuleDialog::new(kind, style);
        d.field = d.fields().first().copied();
        // From the Rules Manager, for what is selected on the sheet whose
        // rules it lists.
        let manager = self.conditional.panel.as_ref();
        let sheet = manager.map_or(self.state.sheet(), |m| m.sheet);
        if !self.settle_rule_ranges(cx) {
            return;
        }
        d.anchor = self.new_rule_anchor(self.state.ranges_for_rule(sheet));
        self.open_rule_dialog(d, window, cx);
    }

    /// Opens the dialog on the rule at `index` of those the Rules Manager
    /// lists: Edit Rule.
    pub(in crate::workbook::conditional) fn edit_rule_dialog(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settle_rule_ranges(cx) {
            return;
        }
        let manager = self.conditional.panel.as_ref();
        let rule = manager.and_then(|m| m.draft.rules(m.sheet).get(index));
        let dialog = rule.and_then(|r| {
            let anchor = r.anchor();
            let mut d = RuleDialog::of(r, index, self.rule_writing(anchor))?;
            d.anchor = anchor;
            Some(d)
        });
        if let Some(d) = dialog {
            self.open_rule_dialog(d, window, cx);
        }
    }

    /// Opens `d` over the grid or over the Rules Manager, which waits
    /// under it; another dialog keeps it from opening.
    fn open_rule_dialog(&mut self, mut d: RuleDialog, window: &mut Window, cx: &mut Context<Self>) {
        let managing = std::mem::take(&mut self.conditional.panel);
        let free = !self.is_modal() && self.state.commit();
        self.conditional.panel = managing;
        if free {
            d.held = self.dialog_keys.held();
            d.dates = self.state.book.date_system();
            self.conditional.pending = None;
            self.conditional.dialog = Some(d);
            window.focus(&self.conditional.dialog_focus, cx);
        }
        cx.notify();
    }

    /// Closes the dialog; the Rules Manager has the keyboard back when
    /// the dialog opened over it.
    pub(in crate::workbook::conditional) fn close_rule_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.conditional.dialog.take() else {
            return;
        };
        if self.conditional.panel.is_some() {
            self.dialog_keys.hold(d.held);
            window.focus(&self.conditional.panel_focus, cx);
        } else {
            self.dialog_keys.enter_field();
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// OK: makes the rule for the selection, as one step of Undo, or hands
    /// it or the rule edited to the Rules Manager. An entry that will not do is said and its
    /// field entered.
    fn confirm_rule_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.conditional.dialog else {
            return;
        };
        let writing = self.state.writing_at(d.anchor);
        let (rule, format) = match d.build(writing) {
            Ok(made) => made,
            Err((field, said)) => {
                d.error = Some(said);
                if field.is_some() {
                    d.enter(field);
                    self.dialog_keys.enter_field();
                }
                cx.notify();
                return;
            }
        };
        let (editing, stop) = (d.editing, d.stops());
        let made = match self.conditional.panel.take() {
            None => {
                let mut made = Ok(());
                self.apply(cx, |s| made = s.add_conditional_rule(rule, format, stop));
                made
            }
            // The Rules Manager puts it into the workbook.
            Some(mut manager) => {
                let sheet = manager.sheet;
                let was = editing.and_then(|i| manager.draft.rules(sheet).get(i));
                let ranges = match was {
                    Some(was) => was.ranges.clone(),
                    None => self.state.ranges_for_rule(sheet),
                };
                let made = self.state.made_rule(was, ranges, rule, format, stop);
                let made = made.map(|rule| match editing {
                    Some(index) => manager.draft.replace(sheet, index, rule),
                    // A new rule is the first of the sheet's.
                    None => {
                        manager.draft.insert(sheet, 0, rule);
                        manager.selected = Some(0);
                    }
                });
                self.conditional.panel = Some(manager);
                made
            }
        };
        match made {
            Ok(()) => self.close_rule_dialog(window, cx),
            Err(said) => {
                if let Some(d) = &mut self.conditional.dialog {
                    d.error = Some(said);
                }
                cx.notify();
            }
        }
    }

    /// Runs `change` on the dialog, which is drawn again; what it could
    /// not take a moment ago is forgotten.
    fn rule_dialog_mut(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut RuleDialog, Writing),
    ) {
        if let Some(d) = &mut self.conditional.dialog {
            let writing = self.state.writing_at(d.anchor);
            d.error = None;
            change(d, writing);
            cx.notify();
        }
    }

    /// Format…: Format Cells over the dialog, on the rule's format.
    pub(super) fn format_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.dialog_keys.held();
        let Some(d) = &mut self.conditional.dialog else {
            return;
        };
        d.held = held;
        let format = d.format;
        self.open_format_for_rule(&format, window, cx);
    }

    /// Format Cells has closed over the dialog: with the format it made,
    /// after OK.
    pub(in crate::workbook) fn rule_format_done(
        &mut self,
        made: Option<zcel_core::StylePatch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &mut self.conditional.dialog else {
            return;
        };
        if let Some(format) = made {
            d.format = format;
        }
        if let Some(held) = d.held.take() {
            self.dialog_keys.hold(Some(held));
        }
        window.focus(&self.conditional.dialog_focus, cx);
        cx.notify();
    }

    /// A combo box of the dialog over `options`, each with Excel's words
    /// for it, showing `current`: `set` runs with the one chosen.
    #[track_caller]
    fn rule_combo<T: Copy + PartialEq + 'static>(
        name: &str,
        options: &[(T, &'static str)],
        current: T,
        width: f32,
        cx: &mut Context<Self>,
        set: impl Fn(&mut RuleDialog, T, Writing) + 'static,
    ) -> Stateful<Div> {
        let names: Vec<SharedString> = options.iter().map(|(_, n)| (*n).into()).collect();
        let at = options.iter().position(|(o, _)| *o == current);
        let options: Rc<[T]> = options.iter().map(|(o, _)| *o).collect();
        widgets::combo(name, &names, at, &[], width, cx, move |this, i, _, cx| {
            let chosen = options[i];
            this.rule_dialog_mut(cx, |d, writing| set(d, chosen, writing));
        })
    }

    /// A combo box that shows a colour of the scale or the bar and drops
    /// the palette, under "Automatic" (the colour Excel's dialog starts
    /// `slot` with) and over "More Colors…".
    #[track_caller]
    fn rule_color(
        name: &str,
        d: &RuleDialog,
        slot: Slot,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let current = d.graded.color(slot);
        let points = match &d.graded.rule {
            Rule::ColorScale(points) => points.len(),
            _ => 0,
        };
        let start = Color::rgb(automatic(slot, points));
        let palette = palette();
        let swatches: Vec<widgets::Swatch> = palette
            .iter()
            .map(|(name, rgb)| (name.clone(), gpui::rgb(*rgb)))
            .collect();
        let at = current.and_then(|c| palette.iter().position(|(_, rgb)| *rgb == c.to_rgb()));
        let other = current.map(|c| {
            let name = SharedString::from(format!("#{:06X}", c.to_rgb()));
            (name, color(c))
        });
        let selected = at.map(|i| i + 1);
        widgets::color_combo(
            name,
            "Automatic",
            &swatches,
            selected,
            other,
            10,
            true,
            width,
            cx,
            move |this, i, window, cx| {
                if i > palette.len() {
                    let done = move |this: &mut Self, c, _: &mut Window, cx: &mut Context<Self>| {
                        this.rule_dialog_mut(cx, |d, _| d.graded.set_color(slot, c));
                    };
                    this.open_more_colors(current, done, window, cx);
                    return;
                }
                let picked = i.checked_sub(1).map_or(start, |i| Color::rgb(palette[i].1));
                this.rule_dialog_mut(cx, |d, _| d.graded.set_color(slot, picked));
            },
        )
    }

    /// A text field of the dialog, named `name` and `width` wide.
    #[track_caller]
    fn rule_field(
        &self,
        d: &RuleDialog,
        field: Field,
        name: &str,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let text = d.buffer_of(field).text();
        let current = d.field == Some(field);
        let target = TextTarget::RuleDialog;
        let enter = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Some(d) = &mut this.conditional.dialog {
                d.enter(Some(field));
                cx.notify();
            }
        };
        // The text a cell contains and how many rank are no references.
        let plain = field == Field::Rank
            || field == Field::First && d.kind == RuleType::Contain && d.contain == Contain::Text;
        let style = (!plain).then_some(BoxStyle {
            from: Some(d.anchor),
            on: self.conditional.panel.as_ref().map(|m| m.sheet),
            ..BoxStyle::FORMULA
        });
        self.dialog_ref_field(target, name, text, current, style, window, cx, enter)
            .w(px(width))
            .flex_none()
    }

    /// The dialog, over a backdrop, with Negative Value and Axis Settings
    /// over it while that is open.
    pub(in crate::workbook) fn render_rule_dialog(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = self.conditional.dialog.as_ref()?;
        // Made before the rows it names, so that Alt+S reaches the list.
        let type_label = dialog::label("&Select a Rule Type:");
        let list = widgets::list_box("Select a Rule Type", LIST_H);
        let mut lit: Option<ElementId> = None;
        let mut rows = Vec::with_capacity(RuleType::ALL.len());
        for (i, (kind, name)) in RuleType::ALL.into_iter().enumerate() {
            let on = d.kind == kind;
            let name = format!("\u{25ba} {name}");
            let current = on && d.buffer_ref().is_none();
            let mut row = widgets::row(i, name, on, current, cx, move |this, _, cx| {
                this.rule_dialog_mut(cx, |d, _| d.set_type(kind));
            });
            if on {
                lit = row.interactivity().element_id.clone();
            }
            rows.push(row.h(px(TYPE_H)));
        }
        let list = list.children(rows);
        let description_label = dialog::label("&Edit the Rule Description:");
        let description = match d.kind {
            RuleType::Values => self.values_description(d, window, cx),
            RuleType::Contain => self.contain_description(d, window, cx),
            RuleType::Ranked => self.ranked_description(d, window, cx),
            RuleType::Average => Self::average_description(d, cx),
            RuleType::Unique => Self::unique_description(d, cx),
            RuleType::Formula => self.formula_description(d, window, cx),
        };
        let preview = Self::rule_preview(d, self.rule_writing(d.anchor), cx);
        let frame = div()
            .mt_1()
            .p_2()
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .flex()
            .flex_col()
            .gap_2()
            .child(description)
            .children(preview);
        let wide = d.has_format() || d.style() == Style::IconSets;
        let width = if wide { DIALOG_W } else { GRADED_W };
        let (opening, negative) = (d.opening, d.negative.clone());
        let waits = negative.is_some() || self.format_cells.dialog.is_some();
        let panel = dialog::panel(d.title(), width, self.bar_height() + 24., window, cx)
            .child(type_label.mt_1())
            .child(div().mt_1().child(list))
            .child(description_label.mt_2())
            .child(frame)
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_rule_dialog),
                dialog::button("Cancel", cx, Self::close_rule_dialog),
            ]));
        // Under a dialog it opened the dialog waits: the keys are the
        // other's.
        let panel = if waits {
            panel
        } else {
            let panel = panel
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.conditional.dialog_focus)
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    this.confirm_rule_dialog(window, cx);
                }))
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_rule_dialog(window, cx);
                }));
            self.text_keys(panel, TextTarget::RuleDialog, cx)
        };
        let over =
            negative.map(|bar| dialog::scope(|| self.render_negative_settings(&bar, window, cx)));
        // The dialog opens with the focus on its list, as Excel's.
        if opening {
            if let Some(d) = &mut self.conditional.dialog {
                d.opening = false;
            }
            if let Some(id) = lit {
                self.dialog_keys.start_on(id);
                // Drawn again, with the focus where it now is.
                let this = cx.entity();
                cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
            }
        }
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel)
                .children(over),
        )
    }

    /// "Format only cells with": what the cells hold, and for a value,
    /// text or date how it compares.
    fn contain_description(&self, d: &RuleDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let heading = dialog::label("F&ormat only cells with:").semibold();
        let what = Self::rule_combo(
            "Format only cells with",
            &Contain::ALL,
            d.contain,
            110.,
            cx,
            |d, contain, _| {
                d.contain = contain;
                d.enter(d.fields().first().copied());
            },
        );
        let mut row = line().child(what);
        match d.contain {
            Contain::CellValue => {
                let how = Self::rule_combo(
                    "Comparison",
                    &COMPARISONS,
                    d.comparison,
                    147.,
                    cx,
                    |d, op, _| d.comparison = op,
                );
                row = row.child(how).child(self.rule_field(
                    d,
                    Field::First,
                    "Value",
                    104.,
                    window,
                    cx,
                ));
                if d.comparison.is_range() {
                    row = row.child(word("and")).child(self.rule_field(
                        d,
                        Field::Second,
                        "Second value",
                        104.,
                        window,
                        cx,
                    ));
                }
            }
            Contain::Text => {
                let how =
                    Self::rule_combo("Text", &TEXT_MATCHES, d.text_match, 147., cx, |d, op, _| {
                        d.text_match = op
                    });
                row = row.child(how).child(self.rule_field(
                    d,
                    Field::First,
                    "Value",
                    230.,
                    window,
                    cx,
                ));
            }
            Contain::Dates => {
                row = row.child(Self::rule_combo(
                    "Dates",
                    &PERIODS,
                    d.period,
                    147.,
                    cx,
                    |d, period, _| d.period = period,
                ));
            }
            Contain::Blanks | Contain::NoBlanks | Contain::Errors | Contain::NoErrors => {}
        }
        div().flex().flex_col().gap_2().child(heading).child(row)
    }

    /// "Format values that rank in the": the top or the bottom, how
    /// many, and whether that is a percentage of the cells.
    fn ranked_description(&self, d: &RuleDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let heading = dialog::label("F&ormat values that rank in the:").semibold();
        let ends = [(false, "Top"), (true, "Bottom")];
        let end = Self::rule_combo(
            "Format values that rank in the",
            &ends,
            d.bottom,
            67.,
            cx,
            |d, bottom, _| d.bottom = bottom,
        );
        let rank = self.rule_field(d, Field::Rank, "Value", 70., window, cx);
        let percent = dialog::checkbox("% of the selected ran&ge", d.percent, cx, |this, _, cx| {
            this.rule_dialog_mut(cx, |d, _| d.percent ^= true);
        });
        let row = line().child(end).child(rank).child(percent);
        div().flex().flex_col().gap_2().child(heading).child(row)
    }

    /// "Format values that are": where they stand to the average.
    fn average_description(d: &RuleDialog, cx: &mut Context<Self>) -> Div {
        let heading = dialog::label("F&ormat values that are:").semibold();
        let options: Vec<(usize, &'static str)> = AVERAGES
            .iter()
            .enumerate()
            .map(|(i, (name, ..))| (i, *name))
            .collect();
        let which = Self::rule_combo(
            "Format values that are",
            &options,
            d.average,
            107.,
            cx,
            |d, i, _| d.average = i,
        );
        let row = line()
            .child(which)
            .child(word("the average for the selected range"));
        div().flex().flex_col().gap_2().child(heading).child(row)
    }

    /// "Format all": the values that repeat, or those that do not.
    fn unique_description(d: &RuleDialog, cx: &mut Context<Self>) -> Div {
        let heading = dialog::label("F&ormat all:").semibold();
        let kinds = [(false, "duplicate"), (true, "unique")];
        let which = Self::rule_combo("Format all", &kinds, d.unique, 77., cx, |d, unique, _| {
            d.unique = unique;
        });
        let row = line()
            .child(which)
            .child(word("values in the selected range"));
        div().flex().flex_col().gap_2().child(heading).child(row)
    }

    /// "Format values where this formula is true".
    fn formula_description(&self, d: &RuleDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let heading = dialog::label("F&ormat values where this formula is true:").semibold();
        let name = "Format values where this formula is true";
        let field = self.rule_field(d, Field::Formula, name, 541., window, cx);
        div().flex().flex_col().gap_2().child(heading).child(field)
    }

    /// "Format all cells based on their values": the Format Style, and
    /// the scale's points, the bar or the icon set under it.
    fn values_description(&self, d: &RuleDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let heading = word("Format all cells based on their values:").semibold();
        let style_label = dialog::label("F&ormat Style:");
        let style = Self::rule_combo(
            "Format Style",
            &Style::ALL,
            d.style(),
            129.,
            cx,
            |d, style, writing| d.set_style(style, writing),
        );
        let mut top = line().child(style_label).child(style);
        let body = match &d.graded.rule {
            Rule::DataBar(bar) => {
                let only =
                    dialog::checkbox("Show &Bar Only", !bar.show_value, cx, |this, _, cx| {
                        this.rule_dialog_mut(cx, |d, _| {
                            if let Some(b) = d.graded.bar_mut() {
                                b.show_value ^= true;
                            }
                        });
                    });
                top = top.child(div().flex_1()).child(only);
                self.bar_description(d, bar, window, cx)
            }
            Rule::IconSet(_) => {
                let reverse = dialog::button("Reverse Icon Or&der", cx, |this, _, cx| {
                    this.rule_dialog_mut(cx, |d, _| {
                        if let Some(set) = d.graded.icons_mut() {
                            set.reverse ^= true;
                        }
                    });
                });
                top = top.child(div().flex_1()).child(reverse);
                self.icons_description(d, window, cx)
            }
            _ => self.points(d, window, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading)
            .child(top)
            .child(body)
    }

    /// The Type and Value rows of a scale's points or a bar's two ends,
    /// a column to each, and for a scale its Color row.
    fn points(&self, d: &RuleDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let scale = matches!(d.graded.rule, Rule::ColorScale(_));
        let fields: Vec<usize> = match &d.graded.rule {
            Rule::ColorScale(points) => (0..points.len()).collect(),
            _ => vec![0, 1],
        };
        let last = fields.len() - 1;
        let names: Vec<&'static str> = fields
            .iter()
            .map(|i| match *i {
                0 => "Minimum",
                i if i == last => "Maximum",
                _ => "Midpoint",
            })
            .collect();
        let width = if fields.len() > 2 { 132. } else { POINT_W };
        let column = |el: Stateful<Div>| div().w(px(width)).flex_none().child(el.w_full());
        let label = |text: Div| text.w(px(LABEL_W)).flex_none();
        let heads = line()
            .child(label(div()))
            .children(names.iter().map(|n| word(n).w(px(width))));
        let mut types = line().child(label(dialog::label("&Type:")));
        for (&field, &name) in fields.iter().zip(&names) {
            types = types.child(column(Self::kind_combo(d, field, name, width, cx)));
        }
        let mut values = line().child(label(dialog::label("&Value:")));
        for (&field, &name) in fields.iter().zip(&names) {
            let name = format!("{name} value");
            values = values.child(column(self.value_box(d, field, &name, width, window, cx)));
        }
        let colors = scale.then(|| {
            let mut row = line().child(label(dialog::label("&Color:")));
            for (&field, &name) in fields.iter().zip(&names) {
                let name = format!("{name} Color");
                let combo = Self::rule_color(&name, d, Slot::Point(field), width, cx);
                row = row.child(column(combo));
            }
            row
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(heads)
            .child(types)
            .child(values)
            .children(colors)
    }

    /// The Type of a threshold: the kinds Excel offers for it.
    #[track_caller]
    fn kind_combo(
        d: &RuleDialog,
        field: usize,
        name: &str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let kinds = d.graded.kinds(field);
        let options: Vec<(ThresholdKind, &'static str)> =
            kinds.iter().map(|k| (*k, graded::kind_label(*k))).collect();
        let current = d.graded.threshold(field).map_or(kinds[0], |t| t.kind);
        Self::rule_combo(name, &options, current, width, cx, move |d, kind, _| {
            let typed = d.values[field].text().to_owned();
            let start = d.graded.set_kind(field, kind, &typed);
            if !kind.has_value() {
                d.values[field] = TextBuffer::default();
                if d.field == Some(Field::Value(field)) {
                    d.field = None;
                }
            } else {
                if let Some(text) = start {
                    d.values[field] = TextBuffer::new(text);
                }
                d.enter(Some(Field::Value(field)));
            }
        })
    }

    /// The Value of a threshold: its field, or a greyed box that says
    /// what stands for a value its kind does not take.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    fn value_box(
        &self,
        d: &RuleDialog,
        field: usize,
        name: &str,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        match d.graded.threshold(field) {
            Some(t) if !t.kind.has_value() => disabled_field(name, no_value(t.kind)).w(px(width)),
            _ => self.rule_field(d, Field::Value(field), name, width, window, cx),
        }
    }

    /// A data bar: its two ends, Bar Appearance, Negative Value and Axis…
    /// and Bar Direction.
    fn bar_description(
        &self,
        d: &RuleDialog,
        bar: &DataBar,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ends = self.points(d, window, cx);
        let fills = [(false, "Solid Fill"), (true, "Gradient Fill")];
        let fill = Self::rule_combo(
            "Fill",
            &fills,
            bar.gradient,
            APPEARANCE_W,
            cx,
            |d, on, _| {
                if let Some(b) = d.graded.bar_mut() {
                    b.gradient = on;
                }
            },
        );
        let borders = [(false, "No Border"), (true, "Solid Border")];
        let bordered = bar.border_color.is_some();
        let border = Self::rule_combo(
            "Border",
            &borders,
            bordered,
            APPEARANCE_W,
            cx,
            |d, on, _| {
                d.graded.set_border(on);
            },
        );
        let under = |label: Div, el: Stateful<Div>| {
            div().flex().flex_col().gap_0p5().child(label).child(el)
        };
        let mut appearance = line()
            .items_end()
            .child(under(dialog::label("&Fill"), fill))
            .child(under(
                dialog::label("&Color"),
                Self::rule_color("Fill Color", d, Slot::BarFill, APPEARANCE_W, cx),
            ))
            .child(under(dialog::label("Bo&rder"), border));
        if bordered {
            appearance = appearance.child(under(
                dialog::label("Co&lor"),
                Self::rule_color("Border Color", d, Slot::BarBorder, APPEARANCE_W, cx),
            ));
        }
        let negative = dialog::button("&Negative Value and Axis\u{2026}", cx, |this, _, cx| {
            this.rule_dialog_mut(cx, |d, _| {
                d.negative = d.graded.bar_mut().map(|b| b.clone());
            });
            this.dialog_keys.enter_field();
        });
        let direction = Self::rule_combo(
            "Bar Direction",
            &DIRECTIONS,
            bar.direction,
            110.,
            cx,
            |d, direction, _| {
                if let Some(b) = d.graded.bar_mut() {
                    b.direction = direction;
                }
            },
        );
        let foot = line()
            .child(negative)
            .child(div().flex_1())
            .child(dialog::label("Bar &Direction:"))
            .child(direction);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(ends)
            .child(word("Bar Appearance:").semibold())
            .child(appearance)
            .child(foot)
    }

    /// An icon set: its style, whether the icons stand alone, and a row
    /// to each icon, highest first, with where it starts.
    fn icons_description(&self, d: &RuleDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let Rule::IconSet(set) = &d.graded.rule else {
            return div();
        };
        let styles: Vec<(IconStyle, &'static str)> = IconStyle::ALL
            .iter()
            .map(|(s, _)| (*s, graded::style_name(*s)))
            .collect();
        // With icons of the user's own the set is no style of the list.
        let style = Self::rule_combo(
            "Icon Style",
            &styles,
            set.style,
            190.,
            cx,
            |d, style, writing| d.regrade(writing, |g| g.set_style(style)),
        );
        let pictures = (0..set.style.count()).rev().map(|i| {
            let (glyph, c) = icon_glyph(set.style, i);
            div().text_color(rgb(c)).child(glyph)
        });
        let only = dialog::checkbox("Show &Icon Only", !set.show_value, cx, |this, _, cx| {
            this.rule_dialog_mut(cx, |d, _| {
                if let Some(set) = d.graded.icons_mut() {
                    set.show_value ^= true;
                }
            });
        });
        let top = line()
            .child(dialog::label("I&con Style:"))
            .child(style)
            .child(div().flex().gap_1().children(pictures))
            .child(div().flex_1())
            .child(only);
        let heads = line()
            .child(word("Icon").w(px(324.)))
            .child(word("Value").w(px(100.)))
            .child(word("Type"));
        let icons = graded::every_icon();
        let mut icon_names: Vec<(Option<(IconStyle, u8)>, &'static str)> =
            vec![(None, "No Cell Icon")];
        // The names live as long as the program: a handful, made once.
        icon_names.extend(
            icons
                .iter()
                .map(|(s, i)| (Some((*s, *i)), icon_name(*s, *i))),
        );
        let n = set.thresholds.len();
        let mut rows = Vec::with_capacity(n);
        for row in (0..n).rev() {
            let shown = d.graded.icon_of_row(row);
            let current = shown.map(|(s, i)| (s, i as u8));
            let name = format!("Icon {}", n - row);
            let icon =
                Self::rule_combo(&name, &icon_names, current, 150., cx, move |d, icon, _| {
                    d.graded.set_icon(row, icon);
                });
            let picture = match shown {
                Some((style, i)) => {
                    let (glyph, c) = icon_glyph(style, i);
                    div().text_color(rgb(c)).child(glyph)
                }
                None => div(),
            };
            let mut line = line().child(icon).child(picture.w(px(16.)).flex_none());
            if row == 0 {
                rows.push(line.child(word(if n > 1 { "otherwise" } else { "" })));
                continue;
            }
            let inclusive = set.thresholds[row].inclusive;
            let operators = [(true, ">="), (false, ">")];
            let name = format!("Operator {}", n - row);
            let op = Self::rule_combo(&name, &operators, inclusive, 54., cx, move |d, on, _| {
                if let Some(set) = d.graded.icons_mut() {
                    set.thresholds[row].inclusive = on;
                }
            });
            let value = self.value_box(d, row, &format!("Value {}", n - row), 100., window, cx);
            let kind = Self::kind_combo(d, row, &format!("Type {}", n - row), 90., cx);
            line = line
                .child(word("when value is").w(px(80.)))
                .child(op)
                .child(value)
                .child(kind);
            rows.push(line);
        }
        let caption = word("Display each icon according to these rules:");
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(top)
            .child(caption.mt_1())
            .child(heads)
            .children(rows)
    }

    /// The Preview row: the format as cells will show it with Format…
    /// beside it, or the scale or the bar. An icon set has none, as in
    /// Excel.
    fn rule_preview(d: &RuleDialog, writing: Writing, cx: &mut Context<Self>) -> Option<Div> {
        let label = word("Preview:");
        if d.has_format() {
            let mut style = CellStyle::default();
            d.format.apply(&mut style);
            let none = d.format.is_empty();
            let sample = styled_text(div(), &style)
                .w(px(PREVIEW.0))
                .h(px(PREVIEW.1))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(style.borders.top.map_or(colors::stroke1(), |b| {
                    b.color.map_or(colors::auto_border(), color)
                }))
                .bg(style.fill.map_or(colors::cell_bg(), color))
                .when(style.font_color.is_none(), |d| {
                    d.text_color(colors::cell_text())
                })
                .child(if none { "No Format Set" } else { "AaBbCcYyZz" });
            let format = dialog::button("&Format\u{2026}", cx, Self::format_rule);
            return Some(line().child(label).child(sample).child(format));
        }
        // The rule as the values typed make it, or as it was.
        let rule = d
            .build(writing)
            .map_or_else(|_| d.graded.rule.clone(), |(rule, _)| rule);
        let strip = div()
            .flex_1()
            .h(px(GRADED_PREVIEW_H))
            .flex()
            .border_1()
            .border_color(colors::stroke1())
            .bg(colors::cell_bg());
        let strip = match &rule {
            Rule::ColorScale(points) => {
                let halves = points.windows(2).map(|pair| {
                    let (from, to) = (color(pair[0].color), color(pair[1].color));
                    let fill = linear_gradient(
                        90.,
                        linear_color_stop(from, 0.),
                        linear_color_stop(to, 1.),
                    );
                    div().flex_1().h_full().bg(fill)
                });
                strip.children(halves)
            }
            Rule::DataBar(bar) => {
                let fill = if bar.gradient {
                    let tip = color(Color::rgb(0xFFFFFF));
                    linear_gradient(
                        90.,
                        linear_color_stop(color(bar.color), 0.),
                        linear_color_stop(tip, 1.),
                    )
                } else {
                    color(bar.color).into()
                };
                strip.child(
                    div()
                        .m_0p5()
                        .w(gpui::relative(0.7))
                        .bg(fill)
                        .when_some(bar.border_color, |d, c| d.border_1().border_color(color(c))),
                )
            }
            _ => return None,
        };
        Some(line().child(label.w(px(LABEL_W))).child(strip))
    }

    /// Runs `change` on the bar of Negative Value and Axis Settings.
    fn negative_mut(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut DataBar)) {
        if let Some(bar) = self
            .conditional
            .dialog
            .as_mut()
            .and_then(|d| d.negative.as_mut())
        {
            change(bar);
            cx.notify();
        }
    }

    /// Closes Negative Value and Axis Settings; with `keep`, after OK,
    /// the bar is as it was set there.
    fn close_negative_settings(&mut self, keep: bool, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.conditional.dialog {
            let bar = d.negative.take();
            if keep && let (Some(bar), Some(of)) = (bar, d.graded.bar_mut()) {
                *of = bar;
            }
            self.dialog_keys.enter_field();
            cx.notify();
        }
    }

    /// A colour of Negative Value and Axis Settings, picked into the bar
    /// that dialog holds.
    #[track_caller]
    fn negative_color(
        name: &str,
        current: Option<Color>,
        slot: Slot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let start = automatic(slot, 0);
        let set = move |bar: &mut DataBar, c: Color| {
            let mut graded = Graded {
                rule: Rule::DataBar(bar.clone()),
            };
            graded.set_color(slot, c);
            if let Rule::DataBar(set) = graded.rule {
                *bar = set;
            }
        };
        let palette = palette();
        let swatches: Vec<widgets::Swatch> = palette
            .iter()
            .map(|(name, rgb)| (name.clone(), gpui::rgb(*rgb)))
            .collect();
        let shown = current.unwrap_or(Color::rgb(start));
        let at = palette.iter().position(|(_, rgb)| *rgb == shown.to_rgb());
        let other = Some((
            SharedString::from(format!("#{:06X}", shown.to_rgb())),
            color(shown),
        ));
        widgets::color_combo(
            name,
            "Automatic",
            &swatches,
            at.map(|i| i + 1),
            other,
            10,
            true,
            COLOR_W,
            cx,
            move |this, i, window, cx| {
                if i > palette.len() {
                    let done = move |this: &mut Self, c, _: &mut Window, cx: &mut Context<Self>| {
                        this.negative_mut(cx, |bar| set(bar, c));
                    };
                    this.open_more_colors(Some(shown), done, window, cx);
                    return;
                }
                let picked = i
                    .checked_sub(1)
                    .map_or(Color::rgb(start), |i| Color::rgb(palette[i].1));
                this.negative_mut(cx, |bar| set(bar, picked));
            },
        )
    }

    /// Negative Value and Axis Settings, over the dialog: the fill and
    /// the border of bars for negative numbers, and where the axis
    /// stands and its colour.
    fn render_negative_settings(
        &self,
        bar: &DataBar,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let own_fill = bar.negative_color.is_some();
        let fill = dialog::group(
            "Negative bar fill color",
            [
                dialog::choice("&Fill color:", own_fill, cx, |this, _, cx| {
                    this.negative_mut(cx, |bar| {
                        bar.negative_color.get_or_insert(Color::rgb(0xFF0000));
                    });
                }),
                dialog::choice(
                    "&Apply same fill color as positive bar",
                    !own_fill,
                    cx,
                    |this, _, cx| this.negative_mut(cx, |bar| bar.negative_color = None),
                ),
            ],
        )
        .flex_col()
        .items_start();
        let fill_color =
            Self::negative_color("Fill color", bar.negative_color, Slot::NegativeFill, cx);
        // A bar with no border has none for negative numbers either.
        let bordered = bar.border_color.is_some();
        let own_border = bar.negative_border_color.is_some();
        let border = bordered.then(|| {
            let group = dialog::group(
                "Negative bar border color",
                [
                    dialog::choice("&Border color:", own_border, cx, |this, _, cx| {
                        this.negative_mut(cx, |bar| {
                            bar.negative_border_color
                                .get_or_insert(Color::rgb(0xFF0000));
                        });
                    }),
                    dialog::choice(
                        "A&pply same border color as positive bar",
                        !own_border,
                        cx,
                        |this, _, cx| this.negative_mut(cx, |bar| bar.negative_border_color = None),
                    ),
                ],
            )
            .flex_col()
            .items_start();
            let color = Self::negative_color(
                "Border color",
                bar.negative_border_color,
                Slot::NegativeBorder,
                cx,
            );
            div()
                .child(dialog::section("Negative bar border color"))
                .child(line().items_start().mt_1().child(group).child(color))
        });
        let axes = [
            (
                BarAxis::Automatic,
                "A&utomatic (display at variable position based on negative values)",
            ),
            (BarAxis::Midpoint, "Cell &midpoint"),
            (
                BarAxis::None,
                "Non&e (show negative value bars in same direction as positive)",
            ),
        ];
        let axis = dialog::group(
            "Axis settings",
            axes.map(|(axis, label)| {
                dialog::choice(label, bar.axis == axis, cx, move |this, _, cx| {
                    this.negative_mut(cx, |bar| bar.axis = axis);
                })
            }),
        )
        .flex_col()
        .items_start();
        let axis_color = Self::negative_color("Axis color", bar.axis_color, Slot::Axis, cx);
        let hint =
            "Select axis position in cell to change the appearance of bars for negative values";
        let top = self.bar_height() + 60.;
        let panel = dialog::panel(
            "Negative Value and Axis Settings",
            NEGATIVE_W,
            top,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.conditional.dialog_focus)
        .child(dialog::section("Negative bar fill color"))
        .child(line().items_start().mt_1().child(fill).child(fill_color))
        .children(border)
        .child(dialog::section("Axis settings"))
        .child(div().mt_1().child(hint))
        .child(div().mt_1().child(axis))
        .child(
            line()
                .mt_1()
                .child(dialog::label("A&xis color:"))
                .child(axis_color),
        )
        .child(dialog::buttons([
            dialog::default_button("OK", cx, |this, _, cx| {
                this.close_negative_settings(true, cx);
            }),
            dialog::button("Cancel", cx, |this, _, cx| {
                this.close_negative_settings(false, cx);
            }),
        ]))
        .on_action(cx.listener(|this, _: &Confirm, _, cx| {
            this.close_negative_settings(true, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, _, cx| {
            this.close_negative_settings(false, cx);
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

/// An icon by the name of its set in Excel's dialog and its place in it,
/// the highest first: "3 Arrows (Colored) 1" is the green arrow up.
fn icon_name(style: IconStyle, index: u8) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashMap<(IconStyle, u8), &'static str>>> = OnceLock::new();
    let names = NAMES.get_or_init(Mutex::default);
    let mut names = names
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    names.entry((style, index)).or_insert_with(|| {
        let place = style.count() - usize::from(index);
        Box::leak(format!("{} {place}", graded::style_name(style)).into_boxed_str())
    })
}
