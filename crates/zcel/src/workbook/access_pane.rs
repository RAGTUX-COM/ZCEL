//! The Accessibility Assistant (Review > Check Accessibility) and the Alt
//! Text pane. The assistant lists what `zcel_core`'s rules find
//! (`book/accessibility.rs`) under Excel's headings; a press on a rule
//! goes through its issues one at a time, each shown on its sheet with
//! what puts it right. A fix is one undo step, and what it settles leaves
//! the list. The Alt Text pane edits the text of the drawing selected.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, ElementId, MouseButton, MouseDownEvent, SharedString, Stateful,
    Window, actions, div, prelude::*, px,
};
use zcel_core::{
    AccessIssue, AccessPlace, AccessRule, CellRef, Color, DrawingId, SheetId, SheetItemPlace,
    TextBuffer, readable_colors,
};

use super::a11y_shell::Access;
use super::controls::{self, Button};
use super::document::Notice;
use super::format_cells::Tab as FormatTab;
use super::task_pane::{self, PaneId};
use super::text_input::{Surface, TextTarget};
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, LINE_H, RenameSheet, Workbook, colors, dialog};
use crate::state::TableOption;

actions!(zcel, [CheckAccessibility, AltText]);

/// A workbook with more cells than this is checked when the pane opens
/// and when asked, not after every change.
const CHECKED_LIVE: usize = 200_000;
const FIELD_H: f32 = 33.;

#[derive(Default)]
pub(super) struct AccessUi {
    issues: Vec<AccessIssue>,
    /// The state's revision the issues are of.
    checked: Option<u64>,
    /// The rule gone through, and which of its issues shows.
    open: Option<(AccessRule, usize)>,
    /// The drawing whose text is edited, the text it had, and the text
    /// typed.
    alt_of: Option<(SheetId, DrawingId)>,
    alt_was: (Option<String>, bool),
    alt: TextBuffer,
}

fn found_label(n: usize) -> String {
    match n {
        0 => "No issues found.".to_owned(),
        1 => "1 issue found".to_owned(),
        n => format!("{n} issues found"),
    }
}

impl Workbook {
    pub(super) fn access_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &CheckAccessibility, window, cx| {
            this.task_panes.access.checked = None;
            this.task_panes.access.open = None;
            this.toggle_task_pane(PaneId::Accessibility, window, cx);
        }))
        .on_action(cx.listener(|this, _: &AltText, window, cx| {
            this.toggle_task_pane(PaneId::AltText, window, cx);
        }))
    }

    /// The issues of `rule`, as last checked.
    fn issues_of(&self, rule: AccessRule) -> Vec<AccessIssue> {
        let issues = &self.task_panes.access.issues;
        issues.iter().filter(|i| i.rule == rule).cloned().collect()
    }

    /// Checks the workbook again after a change, unless it is so large
    /// that this waits to be asked. Whether the list is up to date.
    fn sync_access(&mut self) -> bool {
        let revision = self.state.revision();
        let checked = self.task_panes.access.checked;
        if checked == Some(revision) {
            return true;
        }
        let book = &self.state.book;
        let cells: usize = book.sheet_ids().into_iter().map(|s| book.len(s)).sum();
        if checked.is_some() && cells > CHECKED_LIVE {
            return false;
        }
        let issues = book.accessibility();
        let ui = &mut self.task_panes.access;
        ui.issues = issues;
        ui.checked = Some(revision);
        if let Some((rule, at)) = ui.open {
            let left = ui.issues.iter().filter(|i| i.rule == rule).count();
            ui.open = left.checked_sub(1).map(|last| (rule, at.min(last)));
        }
        true
    }

    /// Shows the issue `at` of a rule: its sheet comes to the front with
    /// its cells or its drawing selected.
    fn show_issue(&mut self, rule: AccessRule, at: usize, cx: &mut Context<Self>) {
        let Some(issue) = self.issues_of(rule).into_iter().nth(at) else {
            self.task_panes.access.open = None;
            cx.notify();
            return;
        };
        if self.task_panes.access.open.is_none() {
            // The rules are gone from the pane, and the ring with them.
            self.dialog_keys.start_on("access-back".into());
        }
        self.task_panes.access.open = Some((rule, at));
        self.go_to_issue(&issue, cx);
    }

    fn go_to_issue(&mut self, issue: &AccessIssue, cx: &mut Context<Self>) {
        let issue = issue.clone();
        self.apply(cx, |s| {
            let place = match &issue.place {
                AccessPlace::Cells(ranges) => ranges.first().copied().map(SheetItemPlace::Cells),
                AccessPlace::Table(_, range) => Some(SheetItemPlace::Cells(*range)),
                AccessPlace::Drawing(id) => Some(SheetItemPlace::Drawing(*id)),
                AccessPlace::Sheet => None,
            };
            let gone = s.go_to_item(issue.sheet, place).is_ok() && s.sheet() == issue.sheet;
            if let AccessPlace::Cells(ranges) = &issue.place
                && gone
                && ranges.len() > 1
            {
                s.select_areas(ranges.clone(), ranges[0].start);
            }
        });
    }

    /// Runs a fix on the issue shown, with its cells selected.
    fn fix_issue(
        &mut self,
        cx: &mut Context<Self>,
        fix: impl FnOnce(&mut crate::state::GridState) -> Result<(), &'static str>,
    ) {
        let Some((rule, at)) = self.task_panes.access.open else {
            return;
        };
        if self.is_calculating() {
            return;
        }
        let Some(issue) = self.issues_of(rule).into_iter().nth(at) else {
            return;
        };
        self.go_to_issue(&issue, cx);
        let mut result = Ok(());
        self.apply(cx, |s| {
            if s.sheet() == issue.sheet {
                result = fix(s);
            }
        });
        if let Err(why) = result {
            self.notice = Some(Notice::error(why));
        }
        cx.notify();
    }

    // ---- Alternative text ----------------------------------------------

    /// The drawing whose text the pane shown edits.
    fn alt_target(&self) -> Option<(SheetId, DrawingId)> {
        match self.task_panes.dock.shown()? {
            PaneId::AltText => {
                let drawing = self.state.selected_drawing()?;
                Some((self.state.sheet(), drawing.id))
            }
            PaneId::Accessibility => {
                let (rule, at) = self.task_panes.access.open?;
                let issue = self.issues_of(rule).into_iter().nth(at)?;
                match issue.place {
                    AccessPlace::Drawing(id) => Some((issue.sheet, id)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Puts the drawing's own text in the field when another drawing is
    /// edited, or its text was changed elsewhere (undone, say).
    fn sync_alt(&mut self) {
        let of = self.alt_target();
        let is = of
            .and_then(|(sheet, id)| self.state.book.drawing(sheet, id))
            .map(|d| (d.description.clone(), d.decorative))
            .unwrap_or_default();
        let ui = &mut self.task_panes.access;
        if ui.alt_of != of || ui.alt_was != is {
            let mut text = TextBuffer::new(is.0.clone().unwrap_or_default());
            text.move_end();
            (ui.alt_of, ui.alt_was, ui.alt) = (of, is, text);
        }
    }

    pub(super) fn alt_buffer_ref(&self) -> Option<&TextBuffer> {
        let ui = &self.task_panes.access;
        let edits = matches!(
            self.task_panes.dock.shown(),
            Some(PaneId::AltText | PaneId::Accessibility)
        );
        (edits && ui.alt_of.is_some() && !ui.alt_was.1).then_some(&ui.alt)
    }

    pub(super) fn alt_buffer(&mut self) -> Option<&mut TextBuffer> {
        self.alt_buffer_ref()?;
        Some(&mut self.task_panes.access.alt)
    }

    /// Whether the field holds something other than the drawing has.
    fn alt_changed(&self) -> bool {
        let ui = &self.task_panes.access;
        ui.alt.text().trim() != ui.alt_was.0.as_deref().unwrap_or_default().trim()
    }

    /// Gives the drawing edited the text typed, or marks it as
    /// decorative, or takes that mark off.
    fn save_alt(&mut self, decorative: bool, cx: &mut Context<Self>) {
        let Some((sheet, id)) = self.task_panes.access.alt_of else {
            return;
        };
        if self.is_calculating() {
            return;
        }
        let text = self.task_panes.access.alt.text().trim().to_owned();
        self.apply(cx, |s| {
            if s.sheet() != sheet {
                s.switch_sheet(sheet);
            }
            if s.sheet() == sheet {
                s.set_alt_text(id, Some(text), decorative);
            }
        });
        if decorative {
            // The field is gone.
            self.dialog_keys.start_on("alt-decorative".into());
        }
    }

    /// The field, and what saves it. Make it inside the pane's other
    /// controls: Tab takes them in turn.
    fn alt_editor(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        self.sync_alt();
        let ui = &self.task_panes.access;
        let decorative = ui.alt_was.1;
        let text = ui.alt.text().to_owned();
        let mut out = div().w_full().flex().flex_col().gap(px(tokens::SPACE_8));
        if !decorative {
            let surface = Surface::Field(TextTarget::AltText);
            let active = self.task_panes.focus.is_focused(window) && !self.dialog_keys.on_control();
            let content = if active || !text.is_empty() {
                self.text_view(surface, LINE_H, window, cx)
            } else {
                div().text_color(colors::fg3()).child("Enter description")
            };
            let content = div().w_full().child(content).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.task_panes.focus, cx);
                    this.dialog_keys.enter_field();
                    this.text_mouse_down(surface, event, window, cx);
                    cx.notify();
                }),
            );
            let el = dialog::field(content, "Alt text", &text, false, true, cx, {
                |this, window, cx| {
                    window.focus(&this.task_panes.focus, cx);
                    cx.notify();
                }
            });
            out = out.child(
                controls::text_field(el, active, false)
                    .h(px(FIELD_H))
                    .w_full(),
            );
            // The field is one line; a longer text shows whole under it.
            if text.chars().count() > 40 {
                out = out.child(
                    div()
                        .type_caption()
                        .text_color(colors::fg2())
                        .child(SharedString::from(text.clone())),
                );
            }
            let ready = self.alt_changed();
            out = out.child(
                div().flex().child(
                    task_pane::button(
                        "alt-save",
                        Access::new(Role::Button, "Save").disabled(!ready),
                        Button::Standard,
                        cx,
                        |this, _, cx| {
                            if this.alt_changed() {
                                this.save_alt(false, cx);
                            }
                        },
                    )
                    .when(!ready, |d| d.text_color(colors::fg3()))
                    .child("Save"),
                ),
            );
        }
        let mark = task_pane::button(
            "alt-decorative",
            Access::new(Role::CheckBox, "Mark as decorative").toggled(decorative),
            Button::Subtle { on: false },
            cx,
            move |this, _, cx| this.save_alt(!decorative, cx),
        )
        .gap(px(tokens::SPACE_8))
        .child(controls::check_mark(decorative, false))
        .child("Mark as decorative");
        out.child(div().flex().child(mark))
    }

    pub(super) fn render_alt_text_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = self.state.selected_drawing().map(|d| d.name.clone());
        let scroll = self.task_panes.scroll.clone();
        let parts: Vec<AnyElement> = dialog::scrolled(&scroll, || match name {
            None => vec![
                said(
                    "alt-none",
                    "Select a picture, chart or shape to describe it.".to_owned(),
                )
                .into_any_element(),
            ],
            Some(name) => vec![
                said("alt-name", name).type_body_strong().into_any_element(),
                said("alt-help", AccessRule::AltText.summary().to_owned()).into_any_element(),
                self.alt_editor(window, cx).into_any_element(),
            ],
        });
        self.access_frame(PaneId::AltText, None, parts, window, cx)
    }

    // ---- The assistant -------------------------------------------------

    /// What puts the issue shown right.
    fn fixes(&mut self, issue: &AccessIssue, window: &Window, cx: &mut Context<Self>) -> Div {
        let row = || {
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(tokens::SPACE_8))
        };
        let plain = |id: &'static str,
                     name: &'static str,
                     cx: &mut Context<Self>,
                     press: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            task_pane::button(
                id,
                Access::new(Role::Button, name),
                Button::Standard,
                cx,
                press,
            )
            .child(name)
        };
        match issue.rule {
            AccessRule::Contrast => {
                let first = match &issue.place {
                    AccessPlace::Cells(ranges) => ranges.first().map(|r| r.start),
                    _ => None,
                };
                let at = first.unwrap_or(CellRef::new(0, 0));
                let (text, behind) = self.state.book.text_colors(issue.sheet, at);
                let offered = readable_colors(text, behind);
                let swatches = offered.into_iter().enumerate().map(|(i, color)| {
                    let name = format!("Text color {:06X}", color.to_rgb());
                    let el = task_pane::button(
                        ("access-color", i),
                        Access::new(Role::Button, name),
                        Button::Standard,
                        cx,
                        move |this, _, cx| this.set_issue_color(color, cx),
                    );
                    // The letters show the colour on what is behind them.
                    el.bg(gpui::rgb(behind.to_rgb()))
                        .text_color(gpui::rgb(color.to_rgb()))
                        .child("Abc")
                });
                let swatches: Vec<Stateful<Div>> = swatches.collect();
                let more = plain(
                    "access-more",
                    "More Font Colors...",
                    cx,
                    |this, window, cx| {
                        let done =
                            |this: &mut Self, color, _: &mut Window, cx: &mut Context<Self>| {
                                this.set_issue_color(color, cx);
                            };
                        this.open_more_colors(None, done, window, cx);
                    },
                );
                let fill = plain("access-fill", "Fill Color...", cx, |this, window, cx| {
                    this.open_format_cells_on(FormatTab::Fill, window, cx);
                });
                let font = plain(
                    "access-font",
                    "Format Cell Font...",
                    cx,
                    |this, window, cx| {
                        this.open_format_cells_on(FormatTab::Font, window, cx);
                    },
                );
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_8))
                    .child(row().children(swatches))
                    .child(row().child(more).child(fill).child(font))
            }
            AccessRule::RedNumbers => row().child(plain(
                "access-number",
                "Format Cell Number...",
                cx,
                |this, window, cx| this.open_format_cells_on(FormatTab::Number, window, cx),
            )),
            AccessRule::AltText => self.alt_editor(window, cx),
            AccessRule::TableHeader => row()
                .child(plain(
                    "access-header",
                    "Insert header row",
                    cx,
                    |this, _, cx| {
                        this.fix_issue(cx, |s| s.toggle_table_option(TableOption::HeaderRow));
                    },
                ))
                .child(plain(
                    "access-first",
                    "Use first column as header",
                    cx,
                    |this, _, cx| {
                        this.fix_issue(cx, |s| s.toggle_table_option(TableOption::FirstColumn));
                    },
                )),
            AccessRule::MergedCells => {
                row().child(plain("access-split", "Split Cells", cx, |this, _, cx| {
                    this.fix_issue(cx, |s| {
                        s.unmerge_cells();
                        Ok(())
                    });
                }))
            }
            AccessRule::SheetName => row().child(plain(
                "access-rename",
                "Rename Sheet",
                cx,
                |this, window, cx| {
                    this.leave_task_pane(window, cx);
                    window.dispatch_action(Box::new(RenameSheet), cx);
                },
            )),
        }
    }

    fn set_issue_color(&mut self, color: Color, cx: &mut Context<Self>) {
        self.fix_issue(cx, |s| {
            s.set_font_color(Some(color));
            Ok(())
        });
    }

    /// Where an issue is, for its heading.
    fn issue_place(&self, issue: &AccessIssue) -> String {
        let book = &self.state.book;
        let sheet = book.sheet_name(issue.sheet);
        match &issue.place {
            AccessPlace::Cells(ranges) => {
                let first = ranges.first().map(ToString::to_string).unwrap_or_default();
                match ranges.len() {
                    0 | 1 => format!("{sheet}, {first}"),
                    n => format!("{sheet}, {first} and {} more", n - 1),
                }
            }
            AccessPlace::Table(name, _) => format!("{sheet}, {name}"),
            AccessPlace::Drawing(id) => {
                let name = book.drawing(issue.sheet, *id).map(|d| d.name.as_str());
                format!("{sheet}, {}", name.unwrap_or_default())
            }
            AccessPlace::Sheet => sheet.to_owned(),
        }
    }

    pub(super) fn render_access_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let current = self.sync_access();
        let scroll = self.task_panes.scroll.clone();
        let open = self.task_panes.access.open.and_then(|(rule, at)| {
            let issues = self.issues_of(rule);
            let issue = issues.get(at)?.clone();
            Some((issue, at, issues.len()))
        });
        let mut first = None;
        let parts: Vec<AnyElement> = dialog::scrolled(&scroll, || {
            let mut parts: Vec<AnyElement> = Vec::new();
            if !current {
                parts.push(
                    task_pane::button(
                        "access-again",
                        Access::new(Role::Button, "Check again"),
                        Button::Standard,
                        cx,
                        |this, _, cx| {
                            this.task_panes.access.checked = None;
                            cx.notify();
                        },
                    )
                    .child("Check again")
                    .into_any_element(),
                );
            }
            match open {
                Some((issue, at, of)) => {
                    first = Some(ElementId::from("access-back"));
                    parts.extend(self.issue_parts(&issue, at, of, window, cx));
                }
                None => parts.extend(self.rule_parts(&mut first, cx)),
            }
            parts
        });
        self.access_frame(PaneId::Accessibility, first, parts, window, cx)
    }

    /// The rules under their headings, each with how often it is broken.
    fn rule_parts(&self, first: &mut Option<ElementId>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let issues = &self.task_panes.access.issues;
        let mut parts = vec![
            said("access-found", found_label(issues.len()))
                .type_body_strong()
                .into_any_element(),
        ];
        let mut heading = "";
        for rule in AccessRule::ALL {
            if rule.category() != heading {
                heading = rule.category();
                parts.push(
                    Access::new(Role::Heading, heading)
                        .apply(div().id(heading))
                        .text_color(colors::fg2())
                        .child(heading)
                        .into_any_element(),
                );
            }
            let count = issues.iter().filter(|i| i.rule == rule).count();
            let id = rule_id(rule);
            if count > 0 && first.is_none() {
                *first = Some(id.clone());
            }
            let access = Access::new(Role::Button, format!("{} - {count}", rule.label()))
                .disabled(count == 0);
            parts.push(
                task_pane::button(id, access, Button::Standard, cx, move |this, _, cx| {
                    if !this.issues_of(rule).is_empty() {
                        this.show_issue(rule, 0, cx);
                    }
                })
                .w_full()
                .justify_between()
                .when(count == 0, |d| d.text_color(colors::fg3()))
                .child(rule.label())
                .child(SharedString::from(count.to_string()))
                .into_any_element(),
            );
        }
        parts
    }

    /// One issue: which it is, where, why it matters and its fixes.
    fn issue_parts(
        &mut self,
        issue: &AccessIssue,
        at: usize,
        of: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let rule = issue.rule;
        let back = task_pane::button(
            "access-back",
            Access::new(Role::Button, "Back"),
            Button::Standard,
            cx,
            move |this, _, cx| {
                this.task_panes.access.open = None;
                this.dialog_keys.start_on(rule_id(rule));
                cx.notify();
            },
        )
        .child("Back");
        let step =
            |id: &'static str, name: &'static str, to: Option<usize>, cx: &mut Context<Self>| {
                task_pane::button(
                    id,
                    Access::new(Role::Button, name).disabled(to.is_none()),
                    Button::Standard,
                    cx,
                    move |this, _, cx| {
                        if let Some(to) = to {
                            this.show_issue(rule, to, cx);
                        }
                    },
                )
                .when(to.is_none(), |d| d.text_color(colors::fg3()))
            };
        let before =
            step("access-before", "Previous issue", at.checked_sub(1), cx).child("Previous");
        let after = Some(at + 1).filter(|n| *n < of);
        let after = step("access-after", "Next issue", after, cx).child("Next");
        let head = div()
            .flex()
            .gap(px(tokens::SPACE_8))
            .child(back)
            .child(before)
            .child(after);
        let count = format!("{} of {of} - {}", at + 1, rule.category());
        let place = self.issue_place(issue);
        vec![
            head.into_any_element(),
            said("access-count", count)
                .text_color(colors::fg2())
                .into_any_element(),
            said("access-rule-name", rule.label().to_owned())
                .type_body_strong()
                .into_any_element(),
            said("access-place", place).into_any_element(),
            said("access-why", rule.summary().to_owned()).into_any_element(),
            self.fixes(issue, window, cx).into_any_element(),
        ]
    }

    fn access_frame(
        &mut self,
        id: PaneId,
        first: Option<ElementId>,
        parts: Vec<AnyElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let body = task_pane::body(("access-body", id as usize))
            .track_scroll(&self.task_panes.scroll)
            .pt(px(task_pane::BODY_INSET))
            .gap(px(tokens::SPACE_12))
            .items_start()
            .children(parts);
        let focus = self.task_panes.focus.clone();
        let pane = self
            .task_pane(id, &focus, first, window, cx)
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                // Enter presses the control the ring is on; in the field
                // it saves the text.
                if this.dialog_keys.on_control() {
                    this.dialog_space(window, cx);
                } else if this.alt_buffer_ref().is_some() && this.alt_changed() {
                    this.save_alt(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_task_pane(window, cx);
            }));
        self.text_keys(pane, TextTarget::AltText, cx)
    }
}

/// The id of a rule's button.
fn rule_id(rule: AccessRule) -> ElementId {
    let at = AccessRule::ALL.iter().position(|r| *r == rule);
    ("access-rule", at.unwrap_or(0)).into()
}

/// A line of the pane, read as it stands.
fn said(id: &'static str, text: String) -> Stateful<Div> {
    Access::new(Role::Label, text.clone())
        .apply(div().id(id))
        .w_full()
        .child(SharedString::from(text))
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, size};
    use zcel_core::{Book, CellRange, MergeError, StylePatch};

    use super::*;
    use crate::workbook::a11y_shell::{Access as Seen, seen};
    use crate::workbook::key_bindings;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn open(cx: &mut TestAppContext, book: Book) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(900.)));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn find(name: &str) -> Seen {
        let frame = seen::last_frame();
        let names: Vec<String> = frame.iter().map(|a| a.label.to_string()).collect();
        frame
            .into_iter()
            .find(|a| a.label == name)
            .unwrap_or_else(|| panic!("no {name:?} among {names:?}"))
    }

    fn picture(wb: &mut Workbook, cx: &mut Context<Workbook>) {
        let bytes = include_bytes!("../../../../assets/icons/fluent/ic_fluent_copy_16_regular.svg");
        let picture = zcel_core::Picture::from_bytes(bytes.to_vec(), Some("svg")).unwrap();
        wb.apply(cx, |s| {
            s.insert_picture(picture, None);
        });
    }

    fn faulty() -> Result<Book, MergeError> {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for cell in ["A1", "B1", "A2", "B2", "A3", "B3"] {
            book.set_input(sheet, at(cell), "1").unwrap();
        }
        book.set_input(sheet, at("B2"), "").unwrap();
        book.merge(sheet, CellRange::new(at("A2"), at("B2")))?;
        let faint = StylePatch {
            font_color: Some(Some(Color::rgb(0xE0E0E0))),
            ..StylePatch::default()
        };
        book.set_style(sheet, CellRange::single(at("A3")), faint);
        Ok(book)
    }

    #[gpui::test]
    fn each_issue_is_gone_to_and_fixed(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, faulty().unwrap());
        vcx.dispatch_action(CheckAccessibility);
        vcx.run_until_parked();
        assert_eq!(find("2 issues found").role, Role::Label);
        assert!(!find("Hard-to-read text contrast - 1").disabled);
        assert!(find("Missing alt text - 0").disabled);
        // The ring starts on the first rule that found something.
        assert!(find("Hard-to-read text contrast - 1").current);
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        assert_eq!(find("1 of 1 - Color and Contrast").role, Role::Label);
        assert_eq!(find("Sheet1, A3").role, Role::Label);
        wb.read_with(vcx, |wb, _| assert_eq!(wb.state.active(), at("A3")));
        // A colour from those offered settles it, and the list returns.
        wb.update(vcx, |wb, cx| wb.set_issue_color(Color::BLACK, cx));
        vcx.run_until_parked();
        assert_eq!(find("1 issue found").role, Role::Label);
        wb.update(vcx, |wb, cx| {
            wb.show_issue(AccessRule::MergedCells, 0, cx);
            wb.fix_issue(cx, |s| {
                s.unmerge_cells();
                Ok(())
            });
        });
        vcx.run_until_parked();
        assert_eq!(find("No issues found.").role, Role::Label);
        // Each fix is a step of its own.
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        vcx.run_until_parked();
        assert!(!find("Use of merged cells - 1").disabled);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        vcx.run_until_parked();
        assert_eq!(find("2 issues found").role, Role::Label);
    }

    #[gpui::test]
    fn a_drawing_is_described_or_marked_decorative(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, Book::new());
        wb.update(vcx, picture);
        let text = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let sheet = wb.state.sheet();
                let d = wb.state.book.drawings(sheet).next().unwrap();
                (d.description.clone(), d.decorative)
            })
        };
        vcx.dispatch_action(CheckAccessibility);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.show_issue(AccessRule::AltText, 0, cx));
        vcx.run_until_parked();
        assert!(find("Save").disabled);
        wb.update_in(vcx, |wb, window, cx| {
            wb.dialog_keys.enter_field();
            window.focus(&wb.task_panes.focus.clone(), cx);
            cx.notify();
        });
        vcx.run_until_parked();
        vcx.simulate_input("Two pages");
        vcx.run_until_parked();
        assert!(!find("Save").disabled);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(text(&wb, vcx), (Some("Two pages".to_owned()), false));
        assert_eq!(find("No issues found.").role, Role::Label);
        // The Alt Text pane has it for the drawing selected.
        wb.update_in(vcx, |wb, window, cx| {
            wb.close_task_pane(PaneId::Accessibility, window, cx);
            let sheet = wb.state.sheet();
            let id = wb.state.book.drawings(sheet).next().unwrap().id;
            wb.apply(cx, |s| s.select_drawing(Some(id)));
        });
        vcx.dispatch_action(AltText);
        vcx.run_until_parked();
        assert_eq!(find("Alt text").value.as_deref(), Some("Two pages"));
        wb.update(vcx, |wb, cx| wb.save_alt(true, cx));
        vcx.run_until_parked();
        assert_eq!(text(&wb, vcx), (None, true));
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        vcx.run_until_parked();
        assert_eq!(text(&wb, vcx), (Some("Two pages".to_owned()), false));
    }
}
