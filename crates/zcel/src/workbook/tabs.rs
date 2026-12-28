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

use super::a11y_shell::{Access, Press, on_press, on_set_text};
use super::chrome::{self, BarButton, icon};
use super::document::Notice;
use super::sheet_group::{SelectAllSheets, UngroupSheets};
use super::text_input::{Surface, TextTarget};
use super::{
    Cancel, Confirm, DeleteSheet, Drag, InsertSheet, LINE_H, RenameSheet, TabNext, TabPrev,
    Workbook, colors,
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

/// Height of the bar (`docs/design.md`, 3.8).
pub(super) const TAB_BAR_H: f32 = 32.;
const TAB_CONTEXT: &str = "SheetTab";
/// Padding inside a tab, on each side of its name.
const TAB_PAD: f32 = 13.;
/// The two scroll buttons: where the first starts, and the side of each.
const SCROLL_LEFT: f32 = 9.;
const SCROLL_W: f32 = 32.;
/// The gap between the scroll buttons and the first tab, which so starts
/// 105 from the left.
const TABS_GAP: f32 = 32.;
/// Side of the new-sheet button.
const ADD_W: f32 = 32.;
/// Side of the chevrons and of the plus.
const GLYPH: f32 = 12.;
/// How far above the bar's bottom the active tab ends.
const ACTIVE_BOTTOM: f32 = 4.;
/// The active tab's underline: its inset from the tab's sides, and how
/// far above the tab's bottom its top is.
const UNDERLINE_INSET: f32 = 8.;
const UNDERLINE_ABOVE: f32 = 5.;
/// Height of the line between two inactive tabs.
const SEPARATOR_H: f32 = 16.;
/// Thickness of the strip that shows a tab's colour.
const TAB_COLOR_H: f32 = 3.;
/// The least width of a tab being renamed.
const RENAME_MIN_W: f32 = 60.;

/// The tabs the bar shows: from `first`, `shown` of them, and where its
/// scroll is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TabsShown {
    pub scroll: usize,
    pub first: usize,
    pub shown: usize,
}

/// The tabs of `count` a bar `available` pixels wide shows: all of them
/// when they fit, else from `scroll`, moved on just enough that the tab
/// `active` is shown, as many as fit (one at least). `width` gives the
/// width of a tab; it is asked only for the tabs that decide, each once,
/// so a book of hundreds of sheets costs a frame no more than the bar
/// holds.
pub(super) fn tabs_shown(
    count: usize,
    active: usize,
    scroll: usize,
    available: f32,
    mut width: impl FnMut(usize) -> f32,
) -> TabsShown {
    if count == 0 {
        return TabsShown {
            scroll: 0,
            first: 0,
            shown: 0,
        };
    }
    let active = active.min(count - 1);
    let mut measured: Vec<Option<f32>> = vec![None; count];
    let mut width = |i: usize| *measured[i].get_or_insert_with(|| width(i));
    // Whether they all fit, measured until they do not.
    let mut total = 0.;
    let overflow = (0..count).any(|i| {
        total += width(i);
        total > available
    });
    // Back from the active tab as far as they fit, but not before where
    // the bar was scrolled to.
    let mut scroll = scroll.min(active);
    let mut from = active;
    let mut used = width(active);
    while from > scroll && used + width(from - 1) <= available {
        from -= 1;
        used += width(from);
    }
    scroll = from;
    if !overflow {
        return TabsShown {
            scroll,
            first: 0,
            shown: count,
        };
    }
    let (mut used, mut shown) = (0., 0);
    for i in scroll..count {
        let w = width(i);
        if used + w > available && shown > 0 {
            break;
        }
        used += w;
        shown += 1;
    }
    TabsShown {
        scroll,
        first: scroll,
        shown,
    }
}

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
            let made = this.state.steps_made();
            let mut result = Ok(());
            this.update(cx, |s| result = s.duplicate_sheet());
            if let Err(e) = result {
                this.notice = Some(Notice::error(e.to_string()));
            } else if this.state.steps_made() != made {
                this.say_code_stays();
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
        let select_all = MenuItem::action("Select All Sheets", SelectAllSheets);
        let ungroup = MenuItem::action("Ungroup Sheets", UngroupSheets);
        let grouped = self.state.is_grouped();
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
        items.push(MenuItem::separator());
        items.push(select_all);
        if grouped {
            items.push(ungroup);
        }
        items
    }

    /// Width a tab takes for `name`: its text, semibold on the active
    /// tab, and the padding on each side.
    fn tab_width(&self, name: &str, active: bool, window: &Window, cx: &Context<Self>) -> f32 {
        let style = if active {
            tokens::TYPE_SHEET_SELECTED
        } else {
            tokens::TYPE_SHEET
        };
        chrome::text_width(window, cx, name, style).ceil() + 2. * TAB_PAD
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
        let tabs_left = SCROLL_LEFT + 2. * SCROLL_W + TABS_GAP;
        // The tabs have the bar's share left of the horizontal scroll bar.
        let available = self.tab_area_width(self.sheet_width(window))
            - tabs_left
            - tokens::STROKE_THICK
            - ADD_W;

        // Keep the current tab on screen, then show as many as fit from
        // the first shown, measuring only the tabs that decide that.
        let active_ix = sheets.iter().position(|s| *s == current).unwrap_or(0);
        let shown = tabs_shown(sheets.len(), active_ix, self.tab_scroll, available, |i| {
            let name = self.state.book.sheet_name(sheets[i]);
            self.tab_width(name, sheets[i] == current, window, cx)
        });
        self.tab_scroll = shown.scroll;
        let TabsShown { first, shown, .. } = shown;

        let drag_target = match self.drag {
            Drag::Tab { target, .. } => Some(target),
            _ => None,
        };
        // The bar's content, under the line along its top.
        let inner_h = TAB_BAR_H - f32::from(tokens::stroke_hairline(window));
        let mut tabs: Vec<Stateful<Div>> = Vec::with_capacity(shown);
        for (i, sheet) in sheets.iter().enumerate().skip(first).take(shown) {
            let active = *sheet == current;
            // A line parts two inactive tabs.
            let parted = !active
                && i + 1 < first + shown
                && sheets.get(i + 1).is_some_and(|next| *next != current);
            let tab = self.render_tab(*sheet, (i, sheets.len()), (active, parted), window, cx);
            // The drop mark before this tab (or after the last).
            let marked = drag_target == Some(i);
            tabs.push(tab.when(marked, |d| {
                d.border_l_2().border_color(colors::brand_stroke())
            }));
        }
        let end_marked = drag_target == Some(sheets.len());

        // The scroll buttons are always there, greyed while there is
        // nothing to scroll to.
        let arrow = |this: &Self,
                     (name, glyph): (&'static str, &'static str),
                     enabled: bool,
                     step: isize,
                     cx: &mut Context<Self>| {
            let press: Press = Rc::new(move |this, _, cx| {
                this.tab_scroll = (this.tab_scroll as isize + step).max(0) as usize;
                cx.notify();
            });
            let button = BarButton::new(Access::new(Role::Button, name), (SCROLL_W, inner_h))
                .enabled(enabled);
            this.chrome_button(name, button, press, cx).child(icon(
                glyph,
                GLYPH,
                if enabled {
                    colors::fg2()
                } else {
                    colors::fg_disabled()
                },
            ))
        };
        let left = arrow(
            self,
            ("Scroll Tabs Left", "chevron_left"),
            first > 0,
            -1,
            cx,
        );
        let right = arrow(
            self,
            ("Scroll Tabs Right", "chevron_right"),
            first + shown < sheets.len(),
            1,
            cx,
        );
        let add_sheet: Press = Rc::new(|this, window, cx| {
            window.focus(&this.focus, cx);
            this.update(cx, |s| s.add_sheet());
        });
        let scroll = self.tab_bar_scroll(window, cx);
        let add = self
            .chrome_button(
                "add-sheet",
                BarButton::new(Access::new(Role::Button, "New Sheet"), (ADD_W, inner_h)),
                add_sheet,
                cx,
            )
            .child(icon("add", GLYPH, colors::fg2()));
        // The tabs are a tab list, the current sheet's tab selected.
        Access::new(Role::TabList, "Sheets")
            .apply(div().id("sheet-tabs"))
            .h(px(TAB_BAR_H))
            .flex()
            .flex_none()
            .items_start()
            .bg(colors::bg4())
            .border_t(tokens::stroke_hairline(window))
            .border_color(colors::stroke2())
            .type_sheet()
            .overflow_hidden()
            .child(div().w(px(SCROLL_LEFT)).flex_none())
            .child(left)
            .child(right)
            .child(div().w(px(TABS_GAP)).flex_none())
            .children(tabs)
            .child(
                div()
                    .h_full()
                    .flex_none()
                    .w(px(tokens::STROKE_THICK))
                    .when(end_marked, |d| d.bg(colors::brand_stroke())),
            )
            .child(add)
            // The rest of the bar, right of the tabs: the horizontal
            // scroll bar, as in Excel (`docs/design.md`, 3.9).
            .child(
                div()
                    .id("sheet-tabs-rest")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .justify_end()
                    .child(scroll),
            )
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
    /// and while it is renamed a text field with the focus. The active
    /// tab is the sheet's white in both themes, with the brand underline;
    /// `parted` draws the line between this tab and an inactive one
    /// after it.
    fn render_tab(
        &self,
        sheet: SheetId,
        (index, count): (usize, usize),
        (active, parted): (bool, bool),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = SharedString::from(self.state.book.sheet_name(sheet).to_owned());
        let grouped = !active && self.state.tab_selected(sheet);
        let el = div().id(("sheet-tab", index));
        let renaming = active && self.renaming.is_some();
        let el = if renaming {
            let text = self.renaming.as_ref().map(|b| b.text().to_owned());
            let el = Access::new(Role::TextInput, "Sheet Name")
                .value(text.unwrap_or_default())
                .editable()
                .apply(el);
            let enter: Press = Rc::new(|this, window, cx| window.focus(&this.rename_focus, cx));
            on_set_text(el, cx, enter)
        } else {
            let switch: Press = Rc::new(move |this, window, cx| {
                if this.charts.picking() {
                    this.chart_pick_sheet(sheet, window, cx);
                    return;
                }
                window.focus(&this.focus, cx);
                this.update_at_once(cx, |s| s.click_sheet(sheet));
            });
            // The tabs of a group are all selected, the sheet shown
            // among them.
            let el = Access::new(Role::Tab, name.clone())
                .selected(active || grouped)
                .place(index, count)
                .apply(el);
            on_press(el, cx, switch)
        };
        let hairline = tokens::stroke_hairline(window);
        let color = self.state.book.tab_color(sheet).map(super::styling::color);
        let tab = el
            .px(px(TAB_PAD))
            .flex()
            .flex_none()
            .items_center()
            .relative()
            // Every name sits where the active tab's does, clear of the
            // underline.
            .when(!active, |d| {
                d.h_full()
                    .pb(px(ACTIVE_BOTTOM))
                    .when(parted, |d| {
                        d.child(
                            div()
                                .absolute()
                                .right_0()
                                .top(px((TAB_BAR_H - SEPARATOR_H) / 2.))
                                .w(hairline)
                                .h(px(SEPARATOR_H))
                                .bg(colors::stroke1()),
                        )
                    })
                    .when_some(color, |d, c| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .h(px(TAB_COLOR_H))
                                .bg(c),
                        )
                    })
                    // A tab grouped with the sheet shown has the sheet's
                    // colour and the underline, its name left regular.
                    .when(grouped, |d| {
                        d.bg(colors::cell_bg()).child(
                            div()
                                .absolute()
                                .left(px(UNDERLINE_INSET))
                                .right(px(UNDERLINE_INSET))
                                .bottom(px(UNDERLINE_ABOVE - tokens::STROKE_THICK))
                                .h(px(tokens::STROKE_THICK))
                                .radius_small()
                                .bg(color.unwrap_or_else(|| gpui::rgba(tokens::BRAND_80))),
                        )
                    })
            })
            // The active tab has the sheet's colour in both themes, and
            // ends above the bar's bottom.
            .when(active, |d| {
                d.h(px(TAB_BAR_H - ACTIVE_BOTTOM) - hairline)
                    .bg(colors::cell_bg())
                    .text_color(colors::sheet_tab_active_text())
                    .type_sheet_selected()
                    .border_l(hairline)
                    .border_r(hairline)
                    .border_b(hairline)
                    .border_color(colors::stroke2())
                    .radius_medium_bottom()
                    .child(
                        // The underline, the brand's green in both themes
                        // unless the tab has a colour of its own.
                        div()
                            .absolute()
                            .left(px(UNDERLINE_INSET))
                            .right(px(UNDERLINE_INSET))
                            .bottom(px(UNDERLINE_ABOVE - tokens::STROKE_THICK))
                            .h(px(tokens::STROKE_THICK))
                            .radius_small()
                            .bg(color.unwrap_or_else(|| gpui::rgba(tokens::BRAND_80))),
                    )
            });

        if renaming {
            let tab =
                tab.key_context(TAB_CONTEXT)
                    .track_focus(&self.rename_focus)
                    .min_w(px(RENAME_MIN_W))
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
            .debug_selector(|| format!("sheet-tab-{index}"))
            .child(name)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.update(cx, |s| s.menu_sheet(sheet));
                    let items = this.tab_menu_items();
                    this.open_menu(items, event.position, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // Keep the root from refocusing itself after we choose focus.
                    cx.stop_propagation();
                    // A dialog that asks for cells may want this sheet's.
                    if this.data_takes_cells() {
                        this.point_data_sheet(sheet, window, cx);
                        return;
                    }
                    if this.charts.picking() {
                        this.chart_pick_sheet(sheet, window, cx);
                        return;
                    }
                    window.focus(&this.focus, cx);
                    // Ctrl adds the sheet to the group or takes it out,
                    // and Shift groups the sheets up to it, as in Excel.
                    let keys = event.modifiers;
                    if keys.control || keys.platform || keys.shift {
                        this.update(cx, |s| {
                            if keys.shift {
                                s.shift_click_sheet(sheet);
                            } else {
                                s.ctrl_click_sheet(sheet);
                            }
                        });
                        return;
                    }
                    this.update_at_once(cx, |s| s.click_sheet(sheet));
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
        // The sheets of a group go together, as in Excel.
        let group = self.state.grouped_sheets();
        let all = group.len() == self.state.book.visible_sheet_ids().len();
        if self.state.book.sheet_count() == 1 || all {
            self.notice = Some(Notice::error(zcel_core::SheetError::LastSheet.to_string()));
            cx.notify();
            return;
        }
        let empty = |s: &SheetId| self.state.book.len(*s) == 0;
        if empty(&sheet) && group.iter().all(empty) {
            self.remove_current_sheet(cx);
            return;
        }
        let name = self.state.book.sheet_name(sheet).to_owned();
        let question = if group.is_empty() {
            format!("Delete the sheet \u{201c}{name}\u{201d}?")
        } else {
            format!("Delete the {} sheets selected?", group.len())
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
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

#[cfg(test)]
mod tests {
    use super::{TabsShown, tabs_shown};

    /// What the bar shows, worked out the slow way: every tab measured,
    /// the scroll moved on a tab at a time until the active one shows.
    fn naive(widths: &[f32], active: usize, scroll: usize, available: f32) -> TabsShown {
        let fits_from = |first: usize| {
            let (mut used, mut n) = (0., 0);
            for w in &widths[first..] {
                if used + w > available && n > 0 {
                    break;
                }
                used += w;
                n += 1;
            }
            n
        };
        let mut scroll = scroll.min(widths.len() - 1).min(active);
        while active >= scroll + fits_from(scroll) && scroll < active {
            scroll += 1;
        }
        let overflow = widths.iter().sum::<f32>() > available;
        let first = if overflow { scroll } else { 0 };
        let shown = if overflow {
            fits_from(first)
        } else {
            widths.len()
        };
        TabsShown {
            scroll,
            first,
            shown,
        }
    }

    #[test]
    fn the_tabs_shown_are_those_that_fit_around_the_active_one() {
        let widths: Vec<f32> = (0..40).map(|i| 60. + (i * 37 % 90) as f32).collect();
        for available in [50., 300., 700., 5000.] {
            for active in [0, 1, 7, 20, 39] {
                for scroll in [0, 3, 20, 39, 60] {
                    let fast = tabs_shown(widths.len(), active, scroll, available, |i| widths[i]);
                    assert_eq!(
                        fast,
                        naive(&widths, active, scroll, available),
                        "{available} {active} {scroll}"
                    );
                }
            }
        }
        // All fit: from the first.
        let all = tabs_shown(3, 2, 0, 1000., |_| 100.);
        assert_eq!((all.first, all.shown), (0, 3));
        assert_eq!(tabs_shown(0, 0, 4, 1000., |_| 100.).shown, 0);
    }

    #[test]
    fn a_book_of_many_sheets_measures_only_the_tabs_on_the_bar() {
        let mut asked = Vec::new();
        let shown = tabs_shown(1000, 500, 0, 1000., |i| {
            asked.push(i);
            100.
        });
        // Tabs 491 to 500 fill the bar.
        assert_eq!(
            shown,
            TabsShown {
                scroll: 491,
                first: 491,
                shown: 10
            }
        );
        // The first eleven tell the tabs do not all fit; the bar's ten and
        // the one either side of them are measured once each.
        let times = asked.len();
        asked.sort_unstable();
        asked.dedup();
        assert_eq!(asked.len(), times, "a tab measured twice");
        assert_eq!(times, 23);
    }
}
