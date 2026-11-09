//! Menus drawn in the window: the popup a right-click opens on cells,
//! headers and sheet tabs, and on platforms without a system menu bar the
//! menu bar itself. Items are GPUI menu items, so the same definitions
//! serve the system menu bar on macOS.

use gpui::{
    Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, OwnedMenu, OwnedMenuItem, Pixels,
    Point, SharedString, Window, anchored, deferred, div, point, prelude::*, px,
};

use super::{Workbook, colors};

/// Height of the in-window menu bar.
pub(super) const MENU_BAR_H: f32 = 26.;
const ITEM_H: f32 = 24.;
const SEPARATOR_H: f32 = 9.;
const MENU_MIN_W: f32 = 180.;
const MENU_PAD_Y: f32 = 4.;

/// A menu that is open: its items, where its top-left corner is, the
/// chain of submenus open under it (by item index at each level), and
/// which title of the menu bar it hangs from, if any.
pub(super) struct OpenMenu {
    items: Vec<OwnedMenuItem>,
    position: Point<Pixels>,
    open_subs: Vec<usize>,
    bar_index: Option<usize>,
}

/// Whether to draw a menu bar in the window: always off macOS, which
/// has the system's, or when `ZCEL_MENU_BAR` is set (to see it there).
pub(super) fn wants_menu_bar() -> bool {
    cfg!(not(target_os = "macos")) || std::env::var_os("ZCEL_MENU_BAR").is_some()
}

/// A key binding as a menu shows it: `⌘⇧V` on macOS, `Ctrl+Shift+V`
/// elsewhere.
fn shortcut_label(keystrokes: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let mut out = String::new();
    for (i, stroke) in keystrokes.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut parts: Vec<&str> = stroke.split('-').collect();
        // A key of `-` itself splits into empty parts.
        if parts.last() == Some(&"") {
            parts.pop();
            parts.pop();
            parts.push("-");
        }
        let (key, mods) = parts.split_last().unwrap_or((&"", &[]));
        for m in mods {
            out.push_str(match (*m, mac) {
                ("cmd", true) => "\u{2318}",
                ("cmd", false) => "Cmd+",
                ("ctrl", true) => "\u{2303}",
                ("ctrl", false) => "Ctrl+",
                ("alt", true) => "\u{2325}",
                ("alt", false) => "Alt+",
                ("shift", true) => "\u{21e7}",
                ("shift", false) => "Shift+",
                (other, _) => other,
            });
        }
        let key = match *key {
            "enter" => "\u{21a9}".to_owned(),
            "escape" => "Esc".to_owned(),
            "backspace" => "\u{232b}".to_owned(),
            "delete" => "\u{2326}".to_owned(),
            "up" => "\u{2191}".to_owned(),
            "down" => "\u{2193}".to_owned(),
            "left" => "\u{2190}".to_owned(),
            "right" => "\u{2192}".to_owned(),
            "pageup" => "PgUp".to_owned(),
            "pagedown" => "PgDn".to_owned(),
            "space" => "Space".to_owned(),
            k if k.len() == 1 => k.to_uppercase(),
            k => {
                let mut c = k.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        };
        out.push_str(&key);
    }
    out
}

/// Pixel height of `item` in a menu.
fn item_height(item: &OwnedMenuItem) -> f32 {
    match item {
        OwnedMenuItem::Separator => SEPARATOR_H,
        _ => ITEM_H,
    }
}

impl Workbook {
    /// Opens `items` as a popup with its top-left corner at `position`.
    pub(super) fn open_menu(
        &mut self,
        items: Vec<MenuItem>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(OpenMenu {
            items: items.into_iter().map(MenuItem::owned).collect(),
            position,
            open_subs: Vec::new(),
            bar_index: None,
        });
        cx.notify();
    }

    /// Opens the `index`th menu of the menu bar under its title.
    fn open_bar_menu(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(menu) = self.menu_bar.get(index) else {
            return;
        };
        self.menu = Some(OpenMenu {
            items: menu.items.clone(),
            position,
            open_subs: Vec::new(),
            bar_index: Some(index),
        });
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// Whether a popup menu is open.
    pub(super) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The menu bar, when the platform has none of its own.
    pub(super) fn render_menu_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !wants_menu_bar() {
            return None;
        }
        let open_index = self.menu.as_ref().and_then(|m| m.bar_index);
        let titles = self.menu_bar.iter().enumerate().map(|(i, menu)| {
            let title = SharedString::from(menu.name.to_string());
            div()
                .id(("menu-title", i))
                .px_2()
                .h_full()
                .flex()
                .items_center()
                .rounded_sm()
                .cursor_pointer()
                .when(open_index == Some(i), |d| {
                    d.bg(colors::header_active_bg())
                        .text_color(colors::accent())
                })
                .hover(|d| d.bg(colors::header_active_bg()))
                .child(title)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if this.menu.as_ref().and_then(|m| m.bar_index) == Some(i) {
                            this.close_menu(cx);
                        } else {
                            let at = point(event.position.x - px(8.), px(MENU_BAR_H));
                            this.open_bar_menu(i, at, cx);
                        }
                    }),
                )
                .on_mouse_move(
                    cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                        // Sliding along the bar while a menu is open switches menus.
                        if let Some(open) = this.menu.as_ref().and_then(|m| m.bar_index)
                            && open != i
                        {
                            let at = point(event.position.x - px(8.), px(MENU_BAR_H));
                            this.open_bar_menu(i, at, cx);
                        }
                    }),
                )
        });
        Some(
            div()
                .h(px(MENU_BAR_H))
                .px_1()
                .flex()
                .items_center()
                .gap_1()
                .bg(colors::header_bg())
                .border_b_1()
                .border_color(colors::header_border())
                .text_sm()
                .children(titles),
        )
    }

    /// The open popup menu and its submenus, over a backdrop that closes
    /// them when clicked.
    pub(super) fn render_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let menu = self.menu.as_ref()?;
        let mut popups = Vec::new();
        let mut items = &menu.items;
        let mut position = menu.position;
        let mut path: Vec<usize> = Vec::new();
        loop {
            let open_sub = menu.open_subs.get(path.len()).copied();
            popups.push(self.render_menu_list(items, position, &path, open_sub, window, cx));
            let Some(sub) = open_sub else {
                break;
            };
            let Some(OwnedMenuItem::Submenu(submenu)) = items.get(sub) else {
                break;
            };
            // The submenu opens beside its item.
            let y_offset: f32 = items[..sub].iter().map(item_height).sum::<f32>() + MENU_PAD_Y;
            position = point(
                position.x + px(MENU_MIN_W),
                position.y + px(y_offset - MENU_PAD_Y),
            );
            path.push(sub);
            items = &submenu.items;
        }
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.close_menu(cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.close_menu(cx);
                    }),
                )
                .children(popups),
        )
    }

    /// One level of a menu: a list of its items at `position`. `path` is
    /// the chain of submenu indices that led here, so hovering an item
    /// can open its submenu in the right place.
    fn render_menu_list(
        &self,
        items: &[OwnedMenuItem],
        position: Point<Pixels>,
        path: &[usize],
        open_sub: Option<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let path: Vec<usize> = path.to_vec();
        let rows: Vec<Div> = items
            .iter()
            .enumerate()
            .map(|(i, item)| match item {
                OwnedMenuItem::Separator => div()
                    .h(px(SEPARATOR_H))
                    .flex()
                    .items_center()
                    .px_2()
                    .child(div().h(px(1.)).w_full().bg(colors::header_border())),
                OwnedMenuItem::Submenu(submenu) => {
                    let path = path.clone();
                    div()
                        .h(px(ITEM_H))
                        .px_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .when(open_sub == Some(i), |d| d.bg(colors::header_active_bg()))
                        .hover(|d| d.bg(colors::header_active_bg()))
                        .child(SharedString::from(submenu.name.to_string()))
                        .child(div().text_color(colors::muted()).child("\u{203a}"))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if let Some(menu) = &mut this.menu
                                && menu.open_subs.get(path.len()) != Some(&i)
                            {
                                menu.open_subs.truncate(path.len());
                                menu.open_subs.push(i);
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                        )
                }
                OwnedMenuItem::SystemMenu(_) => div(),
                OwnedMenuItem::Action { name, action, .. } => {
                    let shortcut = {
                        // GPUI gives the action's name for an unbound action.
                        let keys = window.keystroke_text_for(action.as_ref());
                        (!keys.is_empty() && keys != action.name()).then(|| shortcut_label(&keys))
                    };
                    let action = action.boxed_clone();
                    let path = path.clone();
                    div()
                        .h(px(ITEM_H))
                        .px_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .cursor_pointer()
                        .hover(|d| d.bg(colors::header_active_bg()))
                        .child(SharedString::from(name.clone()))
                        .children(shortcut.map(|s| {
                            div()
                                .text_color(colors::muted())
                                .child(SharedString::from(s))
                        }))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            // Leaving a submenu's item closes the submenu.
                            if let Some(menu) = &mut this.menu
                                && menu.open_subs.len() > path.len()
                            {
                                menu.open_subs.truncate(path.len());
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.close_menu(cx);
                                window.focus(&this.focus);
                                window.dispatch_action(action.boxed_clone(), cx);
                            }),
                        )
                }
            })
            .collect();
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(4.))
                .child(
                    div()
                        .min_w(px(MENU_MIN_W))
                        .py(px(MENU_PAD_Y))
                        .flex()
                        .flex_col()
                        .bg(colors::surface())
                        .border_1()
                        .border_color(colors::header_border())
                        .rounded_md()
                        .shadow_lg()
                        .text_sm()
                        .text_color(colors::text())
                        .children(rows)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                        ),
                ),
        )
    }
}

/// The menus as the window draws them.
pub(super) fn owned_menus(menus: Vec<Menu>) -> Vec<OwnedMenu> {
    menus.into_iter().map(Menu::owned).collect()
}

#[cfg(test)]
mod tests {
    use super::shortcut_label;

    #[test]
    fn shortcuts_read_as_menus_show_them() {
        let label = shortcut_label("cmd-shift-v");
        if cfg!(target_os = "macos") {
            assert_eq!(label, "\u{2318}\u{21e7}V");
        } else {
            assert_eq!(label, "Cmd+Shift+V");
        }
        assert!(shortcut_label("ctrl--").ends_with('-'));
        assert!(shortcut_label("f4").ends_with("F4"));
    }
}
