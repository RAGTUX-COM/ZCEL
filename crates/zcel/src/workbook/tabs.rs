//! The sheet tab bar: switching, adding, renaming in place, deleting,
//! duplicating, hiding and colouring sheets, dragging tabs into a new
//! order, and scrolling when the tabs outgrow the window.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Action, Context, Div, MenuItem, MouseButton, MouseDownEvent, MouseMoveEvent, PromptLevel,
    SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{Color, SheetId, TextBuffer};

use super::a11y_shell::{Access, Press, on_press};
use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{
    Cancel, Confirm, DeleteSheet, Drag, InsertSheet, LINE_H, RenameSheet, TabNext, TabPrev,
    Workbook, colors, text_width,
};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [DuplicateSheet, HideSheet, UnhideSheets]);

/// Shows a hidden sheet again.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct UnhideSheet {
    pub sheet: SheetId,
}

/// Colours the current sheet's tab; `None` takes the colour off.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetTabColor {
    pub color: Option<Color>,
}

pub(super) const TAB_BAR_H: f32 = 28.;
const TAB_CONTEXT: &str = "SheetTab";
/// Horizontal padding inside a tab (`px_3` on both sides).
const TAB_PAD: f32 = 24.;
const ADD_W: f32 = 32.;
const ARROW_W: f32 = 22.;

/// The tab colours offered, as other spreadsheets offer them.
const TAB_COLORS: [(&str, u32); 8] = [
    ("Red", 0xFF0000),
    ("Orange", 0xFFC000),
    ("Yellow", 0xFFFF00),
    ("Green", 0x00B050),
    ("Blue", 0x0070C0),
    ("Purple", 0x7030A0),
    ("Gray", 0x808080),
    ("Black", 0x000000),
];

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Duplicate Sheet", DuplicateSheet),
        MenuItem::action("Hide Sheet", HideSheet),
        MenuItem::action("Unhide Sheet…", UnhideSheets),
    ]
}

/// The tab colour submenu.
pub(super) fn color_menu() -> MenuItem {
    let mut items = vec![MenuItem::action("No Color", SetTabColor { color: None })];
    items.extend(TAB_COLORS.iter().map(|(name, rgb)| {
        MenuItem::action(
            *name,
            SetTabColor {
                color: Some(Color::rgb(*rgb)),
            },
        )
    }));
    MenuItem::submenu(gpui::Menu {
        disabled: false,
        name: "Tab Color".into(),
        items,
    })
}

impl Workbook {
    /// The sheet commands beyond the Sheet menu's basics.
    pub(super) fn tab_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &DuplicateSheet, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.duplicate_sheet());
            if let Err(e) = result {
                this.notice = Some(Notice::error(e.to_string()));
            }
        }))
        .on_action(cx.listener(|this, _: &HideSheet, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.hide_sheet());
            if let Err(e) = result {
                this.notice = Some(Notice::error(e.to_string()));
            }
        }))
        .on_action(cx.listener(|this, _: &UnhideSheets, window, cx| {
            this.open_unhide_menu(window, cx);
        }))
        .on_action(cx.listener(|this, action: &UnhideSheet, _, cx| {
            let sheet = action.sheet;
            this.update(cx, |s| s.unhide_sheet(sheet));
        }))
        .on_action(cx.listener(|this, action: &SetTabColor, _, cx| {
            let color = action.color;
            this.update(cx, |s| s.set_tab_color(color));
        }))
    }

    /// A popup listing the hidden sheets, above the tab bar.
    fn open_unhide_menu(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hidden = self.state.hidden_sheets();
        if hidden.is_empty() {
            self.notice = Some(Notice::info("This workbook has no hidden sheets"));
            cx.notify();
            return;
        }
        let items: Vec<MenuItem> = hidden
            .into_iter()
            .map(|(sheet, name)| MenuItem::action(name, UnhideSheet { sheet }))
            .collect();
        let viewport = window.viewport_size();
        let y = f32::from(viewport.height) - super::STATUS_H - TAB_BAR_H - 8.;
        let position = gpui::point(px(8.), px(y - 24. * items.len() as f32));
        self.open_menu(items, position, cx);
    }

    /// The items of a tab's right-click menu.
    fn tab_menu_items(&self) -> Vec<MenuItem> {
        let mut items = vec![
            MenuItem::action("Insert Sheet", InsertSheet),
            MenuItem::action("Duplicate Sheet", DuplicateSheet),
            MenuItem::action("Rename Sheet", RenameSheet),
            MenuItem::action("Delete Sheet", DeleteSheet),
            MenuItem::separator(),
            color_menu(),
            MenuItem::separator(),
            MenuItem::action("Hide Sheet", HideSheet),
        ];
        let hidden = self.state.hidden_sheets();
        if !hidden.is_empty() {
            items.push(MenuItem::submenu(gpui::Menu {
                disabled: false,
                name: "Unhide".into(),
                items: hidden
                    .into_iter()
                    .map(|(sheet, name)| MenuItem::action(name, UnhideSheet { sheet }))
                    .collect(),
            }));
        }
        items
    }

    /// Width a tab takes for `name`.
    fn tab_width(&self, name: &str, window: &Window) -> f32 {
        text_width(window, name) + TAB_PAD + 1.
    }

    pub(super) fn render_tabs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Clicking anywhere else ends a rename, keeping the new name.
        if self.renaming.is_some() && !self.rename_focus.is_focused(window) {
            self.finish_rename(true, window, cx);
        }
        let current = self.state.sheet();
        let sheets = self.state.book.visible_sheet_ids();
        let names: Vec<String> = sheets
            .iter()
            .map(|s| self.state.book.sheet_name(*s).to_owned())
            .collect();
        let widths: Vec<f32> = names.iter().map(|n| self.tab_width(n, window)).collect();
        let available = f32::from(window.viewport_size().width) - ADD_W - 2. * ARROW_W;
        let total: f32 = widths.iter().sum();
        let overflow = total > available;

        // Keep the current tab on screen, then show as many as fit from
        // the first shown.
        let active_ix = sheets.iter().position(|s| *s == current).unwrap_or(0);
        self.tab_scroll = self.tab_scroll.min(sheets.len().saturating_sub(1));
        if active_ix < self.tab_scroll {
            self.tab_scroll = active_ix;
        }
        let fits_from = |first: usize| -> usize {
            let mut used = 0.;
            let mut n = 0;
            for w in &widths[first..] {
                if used + w > available && n > 0 {
                    break;
                }
                used += w;
                n += 1;
            }
            n
        };
        while active_ix >= self.tab_scroll + fits_from(self.tab_scroll)
            && self.tab_scroll < active_ix
        {
            self.tab_scroll += 1;
        }
        let first = if overflow { self.tab_scroll } else { 0 };
        let shown = if overflow {
            fits_from(first)
        } else {
            sheets.len()
        };

        let drag_target = match self.drag {
            Drag::Tab { target, .. } => Some(target),
            _ => None,
        };
        let mut tabs: Vec<Stateful<Div>> = Vec::with_capacity(shown);
        for (i, sheet) in sheets.iter().enumerate().skip(first).take(shown) {
            let tab = self.render_tab(*sheet, (i, sheets.len()), *sheet == current, window, cx);
            // The drop mark before this tab (or after the last).
            let marked = drag_target == Some(i);
            tabs.push(tab.when(marked, |d| {
                d.border_l_2().border_color(colors::brand_stroke())
            }));
        }
        let end_marked = drag_target == Some(sheets.len());

        let arrow = |glyph: &'static str,
                     name: &'static str,
                     enabled: bool,
                     step: isize,
                     cx: &mut Context<Self>| {
            let el = Access::new(Role::Button, name)
                .disabled(!enabled)
                .apply(div().id(name));
            let press: Press = Rc::new(move |this, _, cx| {
                if enabled {
                    this.tab_scroll = (this.tab_scroll as isize + step).max(0) as usize;
                    cx.notify();
                }
            });
            on_press(el, cx, press)
                .w(px(ARROW_W))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(if enabled {
                    colors::fg2()
                } else {
                    colors::fg_disabled()
                })
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(colors::bg1_hover()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.tab_scroll = (this.tab_scroll as isize + step).max(0) as usize;
                                cx.notify();
                            }),
                        )
                })
                .child(glyph)
        };
        let add_sheet: Press = Rc::new(|this, window, cx| {
            window.focus(&this.focus, cx);
            this.update(cx, |s| s.add_sheet());
        });
        let add = Access::new(Role::Button, "New Sheet").apply(div().id("add-sheet"));
        let add = on_press(add, cx, add_sheet)
            .w(px(ADD_W))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(colors::fg2())
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .child("+")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.update(cx, |s| s.add_sheet());
                }),
            );
        // The tabs are a tab list, the current sheet's tab selected.
        Access::new(Role::TabList, "Sheets")
            .apply(div().id("sheet-tabs"))
            .h(px(TAB_BAR_H))
            .flex()
            .bg(colors::bg4())
            .border_t_1()
            .border_color(colors::stroke2())
            .type_sheet()
            .overflow_hidden()
            .when(overflow, |d| {
                d.child(arrow("\u{2039}", "Scroll Tabs Left", first > 0, -1, cx))
                    .child(arrow(
                        "\u{203a}",
                        "Scroll Tabs Right",
                        first + shown < sheets.len(),
                        1,
                        cx,
                    ))
            })
            .children(tabs)
            .child(
                div()
                    .h_full()
                    .w(px(tokens::STROKE_THICK))
                    .when(end_marked, |d| d.bg(colors::brand_stroke())),
            )
            .child(add)
            // Dragging past the tabs drops the sheet at the end.
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left)
                    && let Drag::Tab { sheet, .. } = this.drag
                {
                    let count = this.state.book.visible_sheet_ids().len();
                    this.drag = Drag::Tab {
                        sheet,
                        target: count,
                    };
                    cx.notify();
                }
            }))
    }

    /// The tab of `sheet`, the `index`th of `count`: to a screen reader a
    /// tab named after the sheet, selected when it is the current sheet,
    /// and while it is renamed a text field with the focus.
    fn render_tab(
        &self,
        sheet: SheetId,
        (index, count): (usize, usize),
        active: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = SharedString::from(self.state.book.sheet_name(sheet).to_owned());
        let el = div().id(("sheet-tab", index));
        let renaming = active && self.renaming.is_some();
        let el = if renaming {
            let text = self.renaming.as_ref().map(|b| b.text().to_owned());
            Access::new(Role::TextInput, "Sheet Name")
                .value(text.unwrap_or_default())
                .apply(el)
        } else {
            let switch: Press = Rc::new(move |this, window, cx| {
                window.focus(&this.focus, cx);
                this.update(cx, |s| s.switch_sheet(sheet));
            });
            let el = Access::new(Role::Tab, name.clone())
                .selected(active)
                .place(index, count)
                .apply(el);
            on_press(el, cx, switch)
        };
        let tab = el
            .px_3()
            .flex()
            .flex_none()
            .items_center()
            .border_r_1()
            .border_color(colors::stroke1())
            // The active tab has the sheet's colour in both themes.
            .when(active, |d| {
                d.bg(colors::cell_bg())
                    .text_color(colors::sheet_tab_active_text())
                    .type_sheet_selected()
            })
            .relative()
            .when_some(
                self.state.book.tab_color(sheet).map(super::styling::color),
                |d, c| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(3.))
                            .bg(c),
                    )
                },
            );

        if renaming {
            let tab =
                tab.key_context(TAB_CONTEXT)
                    .track_focus(&self.rename_focus)
                    .min_w(px(60.))
                    .child(self.text_view(Surface::Field(TextTarget::Rename), LINE_H, window, cx))
                    .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                        this.finish_rename(true, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                        this.finish_rename(false, window, cx)
                    }))
                    .on_action(cx.listener(|_, _: &TabNext, _, _| {}))
                    .on_action(cx.listener(|_, _: &TabPrev, _, _| {}));
            return self.text_field(tab, TextTarget::Rename, cx);
        }

        tab.cursor_pointer()
            .when(!active, |d| d.hover(|d| d.bg(colors::bg1_hover())))
            .child(name)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.update(cx, |s| s.switch_sheet(sheet));
                    let items = this.tab_menu_items();
                    this.open_menu(items, event.position, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // Keep the root from refocusing itself after we choose focus.
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.update(cx, |s| s.switch_sheet(sheet));
                    if event.click_count >= 2 {
                        this.start_rename(window, cx);
                    } else {
                        // A drag from here moves the tab.
                        this.drag = Drag::Tab {
                            sheet,
                            target: index,
                        };
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left)
                    && let Drag::Tab {
                        sheet: dragged,
                        target,
                    } = this.drag
                    && target != index
                {
                    cx.stop_propagation();
                    this.drag = Drag::Tab {
                        sheet: dragged,
                        target: index,
                    };
                    cx.notify();
                }
            }))
    }

    /// Mouse release after dragging a tab: moves the sheet before the
    /// tab the pointer is over (or to the end).
    pub(super) fn drop_tab(&mut self, sheet: SheetId, target: usize, cx: &mut Context<Self>) {
        let tabs = self.state.book.visible_sheet_ids();
        let Some(from) = tabs.iter().position(|s| *s == sheet) else {
            return;
        };
        if target == from || target == from + 1 {
            return;
        }
        // Tab positions count visible sheets; the book counts them all.
        let all = self.state.book.sheet_ids();
        let index = match tabs.get(target) {
            Some(before) => all.iter().position(|s| s == before).unwrap_or(all.len()),
            None => all.len(),
        };
        let index = if target > from { index - 1 } else { index };
        self.update(cx, |s| s.move_sheet(sheet, index));
    }

    /// Starts renaming the current sheet in its tab.
    pub(super) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            return;
        }
        let name = self.state.book.sheet_name(self.state.sheet()).to_owned();
        let mut buffer = TextBuffer::new(name);
        buffer.select_all();
        self.renaming = Some(buffer);
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    /// Ends a rename, applying the new name if `keep`. An invalid name keeps
    /// the editor open with the reason in the status bar.
    fn finish_rename(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(buffer) = self.renaming.take() else {
            return;
        };
        if keep && let Err(e) = self.state.rename_sheet(buffer.text().trim()) {
            self.notice = Some(Notice::error(e.to_string()));
            self.renaming = Some(buffer);
            window.focus(&self.rename_focus, cx);
            cx.notify();
            return;
        }
        if keep {
            self.notice = None;
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Deletes the current sheet, asking first unless it is empty.
    pub(super) fn delete_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.state.sheet();
        if self.state.book.sheet_count() == 1 {
            self.notice = Some(Notice::error(zcel_core::SheetError::LastSheet.to_string()));
            cx.notify();
            return;
        }
        if self.state.book.len(sheet) == 0 {
            self.remove_current_sheet(cx);
            return;
        }
        let name = self.state.book.sheet_name(sheet).to_owned();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Delete the sheet \u{201c}{name}\u{201d}?"),
            Some("Its contents will be deleted, and this cannot be undone."),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |wb, cx| {
                    // Only delete if the same sheet is still showing.
                    if wb.state.sheet() == sheet {
                        wb.remove_current_sheet(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn remove_current_sheet(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.state.remove_sheet() {
            self.notice = Some(Notice::error(e.to_string()));
        }
        cx.notify();
    }
}
