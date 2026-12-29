//! The Conditional Formatting Rules Manager: the rules of the selection or
//! of any sheet, changed in a copy that OK and Apply put into the workbook
//! (`state/rule_manager.rs`).

use std::cell::Cell;

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, ScrollHandle, SharedString, Stateful, Window, div,
    prelude::*, px, rgb,
};
use zcel_core::{CellStyle, ConditionalRule, Rule, SheetId, SheetVisibility, TextBuffer};

use super::{RuleType, Style, editable, icon_glyph, localized};
use crate::state::{BoxStyle, RuleDraft};
use crate::workbook::a11y_shell::Press;
use crate::workbook::controls::{self, Glyph};
use crate::workbook::dialog_field::{error_line, glyph_button, row};
use crate::workbook::styling::{color, styled_text};
use crate::workbook::text_input::TextTarget;
use crate::workbook::tokens::TokenStyle;
use crate::workbook::{Cancel, Confirm, Workbook, colors, dialog, widgets};

/// Excel's manager is 850 wide with its frame; its list 173 high with
/// rows 30 high. Its columns are narrowed a little, as the box of Stop If
/// True carries its words here.
const PANEL_W: f32 = 850.;
const PANEL_CONTEXT: &str = "RulesManager";
const LIST_H: f32 = 173.;
const RULE_H: f32 = 30.;
/// Of the list, what its rows have.
const ROWS_H: f32 = LIST_H - controls::LIST_ROW_H - 3.;
const RULE_W: f32 = 240.;
const FORMAT_W: f32 = 200.;
const APPLIES_W: f32 = 240.;
const RULE_BUTTON_W: f32 = 107.;
const SHOW_W: f32 = 150.;

/// The dialog while it is open.
pub(super) struct RulesManager {
    pub(super) draft: RuleDraft,
    /// The sheet whose rules are listed, and whether only those of its
    /// selection are.
    pub(super) sheet: SheetId,
    selection: bool,
    /// The rule selected, by its place among the sheet's.
    pub(super) selected: Option<usize>,
    scroll: ScrollHandle,
    /// The row last scrolled to.
    in_sight: Cell<Option<usize>>,
    /// The rule whose "Applies to" is being typed in, and what it holds.
    applies: Option<(usize, TextBuffer)>,
    error: Option<String>,
}

impl RulesManager {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.applies.as_mut().map(|(_, buffer)| buffer)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.applies.as_ref().map(|(_, buffer)| buffer)
    }
}

impl Workbook {
    /// Manage Rules. It opens on the rules of what is selected, as
    /// Excel's does.
    pub(super) fn open_rules_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_modal() && self.state.commit() {
            self.conditional.panel = Some(RulesManager {
                draft: self.state.rule_draft(),
                sheet: self.state.sheet(),
                selection: true,
                selected: None,
                scroll: ScrollHandle::new(),
                in_sight: Cell::new(None),
                applies: None,
                error: None,
            });
            self.select_first_rule(cx);
            window.focus(&self.conditional.panel_focus, cx);
        }
        cx.notify();
    }

    fn close_rules_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.conditional.panel = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_rules_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.apply_rules(cx) {
            self.close_rules_manager(window, cx);
        }
    }

    /// Puts the changes into the workbook. False when something typed is
    /// no reference, or a protected sheet refuses.
    fn apply_rules(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.settle_rule_ranges(cx) {
            return false;
        }
        let Some(manager) = &mut self.conditional.panel else {
            return true;
        };
        let mut draft = std::mem::take(&mut manager.draft);
        let mut applied = false;
        self.apply(cx, |s| applied = s.apply_rule_draft(&mut draft));
        // What the workbook did not take in the end is not kept.
        if !applied && !draft.is_changed() {
            draft = self.state.rule_draft();
        }
        if let Some(manager) = &mut self.conditional.panel {
            manager.draft = draft;
        }
        cx.notify();
        applied
    }

    /// The places of the rules listed, among those of their sheet.
    fn rules_shown(&self, manager: &RulesManager) -> Vec<usize> {
        let rules = manager.draft.rules(manager.sheet).iter().enumerate();
        let areas = self.state.ranges_for_rule(manager.sheet);
        let of_selection = |rule: &ConditionalRule| {
            let mut ranges = rule.ranges.iter();
            ranges.any(|r| areas.iter().any(|a| a.intersection(r).is_some()))
        };
        rules
            .filter(|(_, rule)| !manager.selection || of_selection(rule))
            .map(|(i, _)| i)
            .collect()
    }

    /// What "Show formatting rules for" offers: the selection, the sheet
    /// shown and each other sheet, with whether only its selection's are
    /// meant.
    fn rule_places(&self) -> Vec<(SharedString, (SheetId, bool))> {
        let here = self.state.sheet();
        let book = &self.state.book;
        let others = book.sheet_ids().into_iter().filter(|s| {
            *s != here
                && !book.is_chart_sheet(*s)
                && book.sheet_visibility(*s) == SheetVisibility::Visible
        });
        let others = others.map(|s| {
            let label = format!("Sheet: {}", book.sheet_name(s));
            (SharedString::from(label), (s, false))
        });
        let first = [
            ("Current Selection".into(), (here, true)),
            ("This Worksheet".into(), (here, false)),
        ];
        first.into_iter().chain(others).collect()
    }

    /// Whether something waits for Apply, what is being typed too.
    fn rules_changed(&self, manager: &RulesManager) -> bool {
        let typed = manager.applies.as_ref().is_some_and(|(i, buffer)| {
            let rule = manager.draft.rules(manager.sheet).get(*i);
            rule.is_some_and(|r| self.state.shown_rule_ranges(r) != buffer.text())
        });
        typed || manager.draft.is_changed()
    }

    /// Gives the rule whose "Applies to" was typed in the cells typed.
    /// False, with the reason said, when they are none.
    pub(super) fn settle_rule_ranges(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(manager) = &mut self.conditional.panel else {
            return true;
        };
        manager.error = None;
        let Some((i, buffer)) = manager.applies.take() else {
            return true;
        };
        let sheet = manager.sheet;
        match self.state.typed_rule_ranges(sheet, buffer.text()) {
            Ok(ranges) => manager.draft.set_ranges(sheet, i, ranges),
            Err(e) => {
                manager.applies = Some((i, buffer));
                manager.error = Some(e);
            }
        }
        cx.notify();
        self.conditional
            .panel
            .as_ref()
            .is_some_and(|m| m.error.is_none())
    }

    /// Runs `change` on the dialog and the sheet listed once what was
    /// typed is settled.
    pub(super) fn settled_rules(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut RulesManager, SheetId),
    ) {
        if self.settle_rule_ranges(cx)
            && let Some(manager) = &mut self.conditional.panel
        {
            let sheet = manager.sheet;
            change(manager, sheet);
        }
        cx.notify();
    }

    /// Makes "Applies to" of a rule the box being typed in.
    fn enter_rule_ranges(&mut self, i: usize, cx: &mut Context<Self>) {
        let manager = self.conditional.panel.as_ref();
        let there = manager.and_then(|m| m.applies.as_ref());
        if there.is_some_and(|(row, _)| *row == i) || !self.settle_rule_ranges(cx) {
            return;
        }
        let Some(manager) = &mut self.conditional.panel else {
            return;
        };
        if let Some(rule) = manager.draft.rules(manager.sheet).get(i) {
            let shown = self.state.shown_rule_ranges(rule);
            manager.selected = Some(i);
            manager.applies = Some((i, TextBuffer::new(shown)));
            self.range_pick.begin();
        }
        cx.notify();
    }

    fn select_first_rule(&mut self, cx: &mut Context<Self>) {
        self.select_rule_row(0, cx);
    }

    /// Selects the rule listed at `row`, or the last.
    fn select_rule_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(manager) = &self.conditional.panel else {
            return;
        };
        let shown = self.rules_shown(manager);
        let selected = shown.get(row).or(shown.last()).copied();
        if let Some(manager) = &mut self.conditional.panel {
            manager.selected = selected;
        }
        cx.notify();
    }

    /// A small picture of what a rule does.
    fn rule_swatch(rule: &ConditionalRule) -> Div {
        let swatch = div()
            .w(px(96.))
            .h(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(colors::stroke1())
            .type_body();
        match &rule.rule {
            Rule::ColorScale(points) => swatch.children(
                points
                    .iter()
                    .map(|p| div().flex_1().h_full().bg(color(p.color))),
            ),
            Rule::DataBar(bar) => swatch.justify_start().child(
                div()
                    .w(px(60.))
                    .h(px(12.))
                    .ml_0p5()
                    .bg(color(bar.color))
                    .opacity(0.8),
            ),
            Rule::IconSet(set) => swatch.gap_1().children((0..set.style.count()).map(|i| {
                let (glyph, c) = icon_glyph(set.style, i);
                div().text_color(rgb(c)).child(glyph)
            })),
            _ => {
                let mut style = CellStyle::default();
                rule.format.apply(&mut style);
                styled_text(swatch, &style)
                    .when_some(style.fill, |d, fill| d.bg(color(fill)))
                    .when_some(style.borders.top, |d, b| {
                        d.border_color(b.color.map_or(colors::auto_border(), color))
                    })
                    .child("AaBbCcYyZz")
            }
        }
    }

    /// Excel's Conditional Formatting Rules Manager: the rules of the
    /// selection or of a sheet in the order they apply, with the buttons
    /// that make, edit, copy, delete and move a rule over the list, and
    /// OK, Close and Apply under it. It is not drawn while the New
    /// Formatting Rule dialog is open over it, and comes back when that
    /// closes.
    pub(in crate::workbook) fn render_rules_panel(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if self.conditional.dialog.is_some() || self.range_pick.is_folded() {
            return None;
        }
        let manager = self.conditional.panel.as_ref()?;
        let sheet = manager.sheet;
        let rules = manager.draft.rules(sheet);
        let shown = self.rules_shown(manager);
        let selected = manager.selected.filter(|i| shown.contains(i));
        let cell = |width: f32| div().w(px(width)).flex_none().overflow_hidden();
        let choices = self.rule_places();
        let labels: Vec<SharedString> = choices.iter().map(|(label, _)| label.clone()).collect();
        let at = choices
            .iter()
            .position(|(_, place)| *place == (manager.sheet, manager.selection));
        let show_label = dialog::label("&Show formatting rules for:");
        let show_box = widgets::combo(
            "Show formatting rules for",
            &labels,
            at,
            &[],
            SHOW_W,
            cx,
            move |this, i, _, cx| {
                let (sheet, selection) = choices[i].1;
                this.settled_rules(cx, |m, _| {
                    (m.sheet, m.selection) = (sheet, selection);
                    m.selected = None;
                });
                this.select_first_rule(cx);
            },
        );
        let show = row().child(show_label).child(show_box);
        // The list is made first, so that the keys start in it; the
        // buttons that act on its selection stand over it.
        let header = div()
            .flex()
            .flex_none()
            .px_1()
            .h(px(controls::LIST_ROW_H + 3.))
            .items_center()
            .border_b_1()
            .border_color(colors::stroke1())
            .child(cell(RULE_W).child("Rule (applied in order shown)"))
            .child(cell(FORMAT_W).child("Format"))
            .child(cell(APPLIES_W).child("Applies to"))
            .child("Stop If True");
        // The rule selected comes into sight when it is another, or has
        // moved.
        let to = selected.and_then(|i| shown.iter().position(|s| *s == i));
        if let Some(row) = to
            && manager.in_sight.replace(Some(row)) != Some(row)
        {
            widgets::show_row_of(&manager.scroll, ROWS_H, RULE_H, row);
        }
        let list = widgets::list_box("Rules", ROWS_H).track_scroll(&manager.scroll);
        let mut rows: Vec<Stateful<Div>> = Vec::with_capacity(shown.len());
        for (at, i) in shown.iter().copied().enumerate() {
            let rule = &rules[i];
            let text = localized(&rule.rule, self.rule_writing(rule.anchor())).to_string();
            let ranges = self.state.shown_rule_ranges(rule);
            let name = format!("{text}, {ranges}");
            let on = selected == Some(i);
            let typed = manager.applies.as_ref().filter(|(row, _)| *row == i);
            let current = on && typed.is_none();
            let option = dialog::option(div(), at, name, on, current, cx, move |this, _, cx| {
                this.settled_rules(cx, |m, _| m.selected = Some(i));
            });
            // A rule that sets no format (a scale, a bar, icons) cannot
            // stop the ones after it: Excel greys its box.
            let stop = if rule.rule.has_format() {
                dialog::checkbox("Stop If True", rule.stop_if_true, cx, move |this, _, cx| {
                    this.settled_rules(cx, |m, sheet| m.draft.toggle_stop(sheet, i));
                })
            } else {
                dialog::disabled_checkbox("Stop If True", false)
            };
            let applies = self
                .dialog_ref_field(
                    TextTarget::RuleRanges,
                    "Applies to",
                    typed.map_or(ranges.as_str(), |(_, buffer)| buffer.text()),
                    typed.is_some(),
                    BoxStyle {
                        on: Some(sheet),
                        ..BoxStyle::REFERENCE
                    },
                    window,
                    cx,
                    move |this, _, cx| this.enter_rule_ranges(i, cx),
                )
                .w(px(APPLIES_W - 8.))
                .mr_2();
            rows.push(
                controls::list_row(option, on, false)
                    .h(px(RULE_H))
                    .cursor_pointer()
                    .child(
                        cell(RULE_W)
                            .whitespace_nowrap()
                            .child(SharedString::from(text)),
                    )
                    .child(cell(FORMAT_W).child(Self::rule_swatch(rule)))
                    .child(div().id(("rule-applies", i)).child(applies))
                    .child(div().id(("rule-stop", i)).child(stop))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.conditional.panel_focus, cx);
                            this.dialog_keys.enter_field();
                            this.settled_rules(cx, |m, _| m.selected = Some(i));
                            if event.click_count >= 2 {
                                this.edit_rule_dialog(i, window, cx);
                            }
                        }),
                    ),
            );
        }
        let list = list.children(rows);
        let chosen = selected.map(|i| (i, editable(&rules[i].rule)));
        let new = dialog::button("&New Rule\u{2026}", cx, |this, window, cx| {
            this.new_rule_dialog(RuleType::Values, Style::TwoColor, window, cx);
        });
        let edit = match chosen {
            Some((i, true)) => dialog::button("&Edit Rule\u{2026}", cx, move |this, window, cx| {
                this.edit_rule_dialog(i, window, cx);
            }),
            _ => dialog::disabled_button("&Edit Rule\u{2026}"),
        };
        let delete = match chosen {
            Some((i, _)) => {
                let row = shown.iter().position(|s| *s == i).unwrap_or(0);
                dialog::button("&Delete Rule", cx, move |this, _, cx| {
                    this.settled_rules(cx, |m, sheet| m.draft.remove(sheet, i));
                    this.select_rule_row(row, cx);
                })
            }
            None => dialog::disabled_button("&Delete Rule"),
        };
        // The copy goes in over the rule copied, and is the one selected.
        let duplicate = match chosen {
            Some((i, _)) => dialog::button("Dupli&cate Rule", cx, move |this, _, cx| {
                this.settled_rules(cx, |m, sheet| m.draft.duplicate(sheet, i));
            }),
            None => dialog::disabled_button("Dupli&cate Rule"),
        };
        let mover = |up: bool| -> Option<Press> {
            let (i, _) = chosen?;
            // Past the next rule listed, and those between that are not.
            let at = shown.iter().position(|s| *s == i)?;
            let to = match up {
                true => *shown.get(at.checked_sub(1)?)?,
                false => *shown.get(at + 1)?,
            };
            Some(std::rc::Rc::new(
                move |this: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
                    this.settled_rules(cx, |m, sheet| {
                        m.draft.move_to(sheet, i, to);
                        m.selected = Some(to);
                    });
                },
            ))
        };
        let bar = row()
            .mt_1()
            .gap(px(controls::BUTTON_GAP - 2.))
            .children([new, edit, delete, duplicate].map(|b| b.min_w(px(RULE_BUTTON_W))))
            .child(glyph_button("Move Up", Glyph::ChevronUp, cx, mover(true)))
            .child(glyph_button(
                "Move Down",
                Glyph::ChevronDown,
                cx,
                mover(false),
            ));
        // Nothing is in the workbook before OK or Apply. Close is Cancel
        // while something waits for them, as in Excel.
        let changed = self.rules_changed(manager);
        let close = if changed { "Cancel" } else { "Close" };
        let apply = match changed {
            true => dialog::button("&Apply", cx, |this, _, cx| {
                this.apply_rules(cx);
            }),
            false => dialog::disabled_button("&Apply"),
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::confirm_rules_manager),
            dialog::button(close, cx, Self::close_rules_manager),
            apply,
        ]);
        let error = error_line(manager.error.as_deref());
        let panel = dialog::panel(
            "Conditional Formatting Rules Manager",
            PANEL_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(PANEL_CONTEXT)
        .track_focus(&self.conditional.panel_focus)
        .child(show.mt_1())
        .child(bar)
        .child(div().mt_1().child(header).child(list))
        .children(error)
        .child(buttons)
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.confirm_rules_manager(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_rules_manager(window, cx);
        }));
        let panel = self.text_keys(panel, TextTarget::RuleRanges, cx);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::{Role, Toggled};
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, StylePatch};

    use super::super::{ManageRules, preset, scale};
    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::key_bindings;
    use crate::workbook::range_pick::{pick, pick_on};

    /// A window over a book of two sheets, with `rules` made one after
    /// another for A1, and the Rules Manager open.
    fn open(
        rules: Vec<Rule>,
        cx: &mut TestAppContext,
    ) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        book.add_sheet(Some("Other"), None).unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            for rule in rules {
                let format = match rule.has_format() {
                    true => preset(0),
                    false => StylePatch::default(),
                };
                wb.add_rule(rule, format, false, cx);
            }
        });
        vcx.dispatch_action(ManageRules);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn of(role: Role, name: &str) -> Access {
        let mut all = seen::last_frame().into_iter();
        all.find(|a| a.role == role && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    fn listed() -> Vec<String> {
        let rows = seen::last_frame().into_iter();
        // The ribbon's galleries have options too.
        let rows = rows.filter(|a| a.role == Role::ListBoxOption && a.label.contains(", =$"));
        rows.map(|a| a.label.to_string()).collect()
    }

    fn formula(text: &str) -> Rule {
        Rule::Expression(text.into())
    }

    /// Enters the box "Applies to" of the `nth` rule listed.
    fn applies(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, nth: usize) {
        let mut sets = seen::sets().into_iter();
        let (.., set) = sets
            .by_ref()
            .filter(|(_, n, _)| n.label == "Applies to")
            .nth(nth)
            .unwrap();
        let shown = seen::last_frame().into_iter();
        let text = shown.filter(|a| a.label == "Applies to").nth(nth).unwrap();
        let text = text.value.unwrap();
        wb.update_in(vcx, |wb, window, cx| set(wb, &text, window, cx));
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn the_rules_manager_is_excels_dialog(cx: &mut TestAppContext) {
        let rules = vec![Rule::Duplicates { unique: false }, scale(&[1, 2, 3])];
        let (wb, vcx) = open(rules, cx);
        of(Role::Dialog, "Conditional Formatting Rules Manager");
        of(Role::ListBox, "Rules");
        let show = of(Role::ComboBox, "Show formatting rules for");
        assert_eq!(show.value.as_deref(), Some("Current Selection"));
        assert_eq!(show.shortcut.as_deref(), Some("Alt+S"));
        for name in ["Apply", "Move Up"] {
            assert!(of(Role::Button, name).disabled, "{name}");
        }
        for name in ["New Rule\u{2026}", "Edit Rule\u{2026}", "Duplicate Rule"] {
            assert!(!of(Role::Button, name).disabled, "{name}");
        }
        assert_eq!(
            of(Role::Button, "Delete Rule").shortcut.as_deref(),
            Some("Alt+D")
        );
        of(Role::Button, "OK");
        of(Role::Button, "Close");
        // Stop If True is a box in each row a format rule has.
        assert!(seen::last_frame().iter().any(|a| a.role == Role::CheckBox
            && a.label == "Stop If True"
            && !a.disabled
            && a.toggled == Some(Toggled::False)));
        // The first rule is selected; Move Down puts it second, and the
        // selection goes with it, so Move Up wakes.
        let first = listed()[0].clone();
        let mut presses = seen::presses().into_iter();
        let (_, down) = presses.find(|(n, _)| n == "Move Down").unwrap();
        wb.update_in(vcx, |wb, window, cx| down(wb, window, cx));
        vcx.run_until_parked();
        assert!(!of(Role::Button, "Move Up").disabled);
        assert!(of(Role::Button, "Move Down").disabled);
        assert_eq!(listed()[1], first);
        // Nothing of it is in the workbook yet: Close has become Cancel,
        // and Escape leaves the rules as they were.
        of(Role::Button, "Cancel");
        assert!(!of(Role::Button, "Apply").disabled);
        press(vcx, "alt-d");
        assert_eq!(listed().len(), 1);
        press(vcx, "escape");
        wb.read_with(vcx, |wb, _| {
            assert!(!wb.conditional.is_modal());
            assert_eq!(wb.state.conditional_rules().len(), 2);
        });
    }

    #[gpui::test]
    fn what_a_rule_applies_to_is_changed_in_its_row(cx: &mut TestAppContext) {
        let (wb, vcx) = open(vec![formula("A1>1"), formula("$B1>2")], cx);
        assert_eq!(
            listed(),
            ["Formula: =$B1>2, =$A$1", "Formula: =A1>1, =$A$1"]
        );
        // Picked on the sheet; its formula goes with the first cell.
        applies(&wb, vcx, 1);
        pick(&wb, vcx, "C4:C6");
        assert!(!of(Role::Button, "Apply").disabled);
        press(vcx, "alt-a");
        let rules = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let rules = wb.state.conditional_rules().iter();
                rules
                    .map(|r| (r.ranges_text(), r.rule.formulas()[0].to_owned()))
                    .collect::<Vec<_>>()
            })
        };
        let kept = [
            ("A1".to_owned(), "$B1>2".to_owned()),
            ("C4:C6".to_owned(), "C4>1".to_owned()),
        ];
        assert_eq!(rules(&wb, vcx), kept);
        assert!(of(Role::Button, "Apply").disabled);
        of(Role::Button, "Close");
        // It is no rule of the selection any more.
        assert_eq!(listed().len(), 1);
        press(vcx, "alt-s down");
        assert_eq!(listed().len(), 2);
        // What is no reference on this sheet is said, and stays.
        applies(&wb, vcx, 0);
        pick_on(&wb, vcx, "Other", "A1");
        press(vcx, "enter");
        let error = |wb: &Workbook| wb.conditional.panel.as_ref().unwrap().error.clone();
        assert_eq!(
            wb.read_with(vcx, |wb, _| error(wb)).as_deref(),
            Some("Reference isn't valid.")
        );
        press(vcx, crate::workbook::primary("a"));
        vcx.simulate_input("=$A$1,$D$2");
        press(vcx, "enter");
        wb.read_with(vcx, |wb, _| assert!(!wb.conditional.is_modal()));
        assert_eq!(rules(&wb, vcx)[0].0, "A1 D2");
        // The two changes are two steps of Undo: Apply's and OK's.
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(rules(&wb, vcx), kept);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(rules(&wb, vcx)[1].0, "A1");
    }

    #[gpui::test]
    fn the_rules_of_another_sheet_are_listed_and_made(cx: &mut TestAppContext) {
        let (wb, vcx) = open(vec![formula("A1>1")], cx);
        press(vcx, "alt-s space");
        let options: Vec<String> = {
            let list = seen::last_frame().into_iter();
            list.filter(|a| a.role == Role::ListBoxOption)
                .map(|a| a.label.to_string())
                .filter(|l| l.contains("Selection") || l.contains("heet"))
                .collect()
        };
        assert_eq!(
            options,
            ["Current Selection", "This Worksheet", "Sheet: Other"]
        );
        press(vcx, "down down enter");
        assert!(listed().is_empty());
        wb.update_in(vcx, |wb, window, cx| {
            wb.new_rule_dialog(RuleType::Unique, Style::TwoColor, window, cx);
        });
        vcx.run_until_parked();
        press(vcx, "enter");
        assert_eq!(listed().len(), 1);
        press(vcx, "enter");
        wb.read_with(vcx, |wb, _| {
            let other = wb.state.book.sheet_by_name("Other").unwrap();
            assert_eq!(wb.state.conditional_rules().len(), 1);
            assert_eq!(wb.state.book.conditional_rules(other).len(), 1);
        });
    }

    /// Of a sheet that is not shown, the cells of the one shown are none.
    #[gpui::test]
    fn cells_picked_for_another_sheets_rules_name_their_sheet(cx: &mut TestAppContext) {
        let (wb, vcx) = open(vec![formula("A1>1")], cx);
        press(vcx, "escape");
        wb.update(vcx, |wb, _| {
            let other = wb.state.book.sheet_by_name("Other").unwrap();
            let rule = wb.state.conditional_rules()[0].clone();
            wb.state.book.add_conditional_rule(other, rule).unwrap();
        });
        vcx.dispatch_action(ManageRules);
        vcx.run_until_parked();
        press(vcx, "alt-s down down");
        assert_eq!(listed().len(), 1);
        applies(&wb, vcx, 0);
        press(vcx, crate::workbook::primary("a"));
        pick(&wb, vcx, "C4");
        let typed = || {
            let mut all = seen::last_frame().into_iter();
            all.find(|a| a.label == "Applies to")
                .unwrap()
                .value
                .unwrap()
        };
        assert_eq!(typed(), "=Sheet1!$C$4");
        press(vcx, crate::workbook::primary("a"));
        pick_on(&wb, vcx, "Other", "C5");
        assert_eq!(typed(), "=$C$5");
        // The formula of a rule made for it the same.
        press(vcx, "alt-e");
        pick(&wb, vcx, "C4");
        let mut all = seen::last_frame().into_iter();
        let field = all.find(|a| a.label.starts_with("Format values where this"));
        let field = field.unwrap().value;
        assert_eq!(field.as_deref(), Some("=C5>1+Sheet1!$C$4"));
        press(vcx, "enter alt-a");
        wb.read_with(vcx, |wb, _| {
            let other = wb.state.book.sheet_by_name("Other").unwrap();
            let rule = &wb.state.book.conditional_rules(other)[0];
            assert_eq!(rule.ranges_text(), "C5");
            assert_eq!(rule.rule.formulas()[0], "C5>1+Sheet1!$C$4");
        });
    }

    /// What was typed in the bar over the sheet is not lost to a
    /// calculation.
    #[gpui::test]
    fn the_rule_bar_waits_for_a_calculation(cx: &mut TestAppContext) {
        let (wb, vcx) = open(vec![], cx);
        press(vcx, "escape");
        wb.update_in(vcx, |wb, window, cx| {
            use super::super::Pending;
            let compare = Pending::Compare(zcel_core::Comparison::Greater);
            wb.open_rule_bar(compare, window, cx);
        });
        vcx.run_until_parked();
        press(vcx, crate::workbook::primary("a"));
        vcx.simulate_input("7");
        vcx.update(|_, cx| crate::workbook::calculating::all_last_long(cx));
        wb.update(vcx, |wb, cx| {
            wb.update_at_once(cx, |s| {
                s.set_cell("H1".parse().unwrap(), "=1+1").unwrap();
            });
            assert!(wb.is_calculating());
        });
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.conditional.pending.is_some(), "the bar waits");
        });
        vcx.executor()
            .advance_clock(std::time::Duration::from_secs(5));
        vcx.run_until_parked();
        press(vcx, "enter");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.conditional.pending.is_none());
            assert_eq!(wb.state.conditional_rules().len(), 1);
        });
    }
}
