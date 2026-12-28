//! The Office Clipboard (Home > Clipboard's launcher): a pane of the last
//! copies made in zcel, the newest first, to paste again one by one or
//! all together. Every window shows the same ones ([`Copies`]). They are
//! in memory only, never in a file or a log, and go when the program
//! ends.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context, Div, ElementId, EntityId, Global, Image, SharedString, Stateful,
    WeakEntity, Window, actions, div, img, prelude::*, px,
};

use super::a11y_shell::Access;
use super::chrome::icon;
use super::controls::Button;
use super::task_pane::{self, PaneId};
use super::tokens;
use super::{Cancel, Confirm, Workbook, colors, dialog};
use crate::state::{Clip, CopiedDrawing, PasteItem, PasteSpecial};

actions!(zcel, [OfficeClipboard]);

/// As many as Excel keeps.
const MOST: usize = 24;
/// What the copies held may weigh together, about, in bytes: the oldest
/// go when a new one takes them past it.
const MOST_WEIGHT: usize = 256 << 20;
/// How much of a copy's text its row shows.
const PREVIEW_LINES: usize = 3;
const PREVIEW_CHARS: usize = 120;
const PICTURE_H: f32 = 56.;

/// What was copied. Cloning one shares it: a copy may be large, and the
/// pane reads the list with every frame.
#[derive(Clone)]
pub(super) enum Held {
    /// Cells, and the window they are of.
    Cells(Arc<Clip>, EntityId),
    /// Text chosen in an entry.
    Text(SharedString),
    /// A chart, a shape or a picture with all its file says of it, and
    /// the window it is of; the image a picture is.
    Drawing(Arc<CopiedDrawing>, WeakEntity<Workbook>, Option<Arc<Image>>),
    /// What Copy as Picture made, and its size at 100%.
    Picture(Arc<Image>, (f32, f32)),
}

impl Held {
    fn weight(&self) -> usize {
        match self {
            Self::Cells(clip, _) => clip.weight(),
            Self::Text(text) => text.len(),
            Self::Drawing(copied, ..) => copied.weight(),
            Self::Picture(image, _) => image.bytes.len(),
        }
    }

    /// The start of what was copied, for its row.
    fn preview(&self) -> String {
        let text = match self {
            Self::Cells(clip, _) => match clip.text_made() {
                Some(text) => text,
                // A large copy's, on its way.
                None => return "Copied cells".to_owned(),
            },
            Self::Text(text) => text,
            Self::Drawing(copied, ..) => return copied.name(),
            Self::Picture(..) => return "Picture".to_owned(),
        };
        // No more is read than is shown: a copy may be a whole sheet.
        let start: String = text.chars().take(PREVIEW_CHARS).collect();
        let lines: Vec<String> = start
            .lines()
            .take(PREVIEW_LINES)
            .map(|line| line.replace('\t', "  "))
            .collect();
        let shown = lines.join("\n");
        match shown.trim() {
            "" => "Empty cells".to_owned(),
            _ => shown,
        }
    }
}

/// The last copies, the newest first, for every window.
#[derive(Default)]
struct Copies {
    items: Vec<(u64, Held)>,
    next: u64,
}

impl Global for Copies {}

impl Copies {
    fn add(&mut self, held: Held) {
        self.next += 1;
        self.items.insert(0, (self.next, held));
        self.items.truncate(MOST);
        let mut weight = 0;
        let fit = self.items.iter().take_while(|(_, held)| {
            weight += held.weight();
            weight <= MOST_WEIGHT
        });
        let fit = fit.count().max(1);
        self.items.truncate(fit);
    }
}

/// Keeps a copy just made, and shows it in every window's pane.
pub(super) fn keep(held: Held, cx: &mut App) {
    cx.default_global::<Copies>().add(held);
    cx.refresh_windows();
}

fn copies(cx: &App) -> Vec<(u64, Held)> {
    let held = cx.try_global::<Copies>();
    held.map(|c| c.items.clone()).unwrap_or_default()
}

impl Workbook {
    pub(super) fn office_clipboard_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &OfficeClipboard, window, cx| {
            this.toggle_task_pane(PaneId::Clipboard, window, cx);
        }))
    }

    /// What pasting `held` in this window puts on the sheet.
    fn paste_item(&self, held: &Held, cx: &Context<Self>) -> Option<PasteItem> {
        match held {
            Held::Cells(clip, window) => {
                let clip = clip.as_ref().clone();
                Some(PasteItem::Cells(Box::new(
                    if *window == cx.entity_id() && self.state.has_source(&clip) {
                        clip.again()
                    } else {
                        clip.foreign()
                    },
                )))
            }
            Held::Text(text) => Some(PasteItem::Cells(Box::new(Clip::from_text(text)))),
            Held::Drawing(copied, from, _) => {
                let here = self.is_of(from, cx);
                Some(PasteItem::Drawing(copied.clone(), here))
            }
            Held::Picture(image, size) => {
                super::clipboard::picture_of(image).map(|p| PasteItem::Picture(p, *size))
            }
        }
    }

    /// Pastes the copy `id` at the selection, or its text into the entry
    /// open.
    fn paste_held(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, held)) = copies(cx).into_iter().find(|(i, _)| *i == id) else {
            return;
        };
        match self.paste_item(&held, cx) {
            Some(PasteItem::Cells(clip)) => {
                // The text is for an entry.
                let typing = self.state.editor().is_some();
                let text = typing.then(|| clip.text().to_owned());
                self.refusable(cx, |s| {
                    s.try_paste_from(Some(*clip), text.as_deref(), &PasteSpecial::default())
                });
            }
            Some(PasteItem::Drawing(copied, here)) => self.update(cx, |s| {
                s.paste_drawing(&copied, here);
            }),
            Some(PasteItem::Picture(picture, size)) => self.update(cx, |s| {
                s.insert_picture_sized(picture, size);
            }),
            None => {}
        }
        self.leave_task_pane(window, cx);
    }

    /// Pastes every copy, the oldest first, each under the one before.
    fn paste_all_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<PasteItem> = copies(cx)
            .iter()
            .rev()
            .filter_map(|(_, held)| self.paste_item(held, cx))
            .collect();
        self.refusable(cx, |s| s.paste_items(items));
        self.leave_task_pane(window, cx);
    }

    pub(super) fn render_office_clipboard(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let items = copies(cx);
        let none = items.is_empty();
        let count = items.len();
        let scroll = self.task_panes.scroll.clone();
        let parts: Vec<AnyElement> = dialog::scrolled(&scroll, || {
            let all = [
                ("clipboard-paste-all", "Paste All"),
                ("clipboard-clear", "Clear All"),
            ]
            .map(|(id, name)| {
                task_pane::button(
                    id,
                    Access::new(Role::Button, name).disabled(none),
                    Button::Standard,
                    cx,
                    move |this, window, cx| {
                        if copies(cx).is_empty() {
                            return;
                        }
                        if id == "clipboard-clear" {
                            cx.default_global::<Copies>().items.clear();
                            cx.refresh_windows();
                        } else {
                            this.paste_all_held(window, cx);
                        }
                    },
                )
                .when(none, |d| d.text_color(colors::fg3()))
                .child(name)
            });
            let mut parts = vec![
                div()
                    .flex()
                    .gap(px(tokens::SPACE_8))
                    .children(all)
                    .into_any_element(),
            ];
            let said = match none {
                true => "Nothing copied yet. What you copy or cut in zcel is listed here.",
                false => "Select an item to paste it:",
            };
            parts.push(
                Access::new(Role::Label, said)
                    .apply(div().id("clipboard-said"))
                    .child(said)
                    .into_any_element(),
            );
            let rows: Vec<Stateful<Div>> = items
                .into_iter()
                .enumerate()
                .map(|(i, (id, held))| self.held_row(i, count, id, &held, cx))
                .collect();
            if !none {
                parts.push(
                    Access::new(Role::List, "Copied items")
                        .apply(div().id("clipboard-items"))
                        .w_full()
                        .flex()
                        .flex_col()
                        .children(rows)
                        .into_any_element(),
                );
            }
            parts
        });
        let body = task_pane::body("clipboard-body")
            .track_scroll(&scroll)
            .pt(px(task_pane::BODY_INSET))
            .gap(px(tokens::SPACE_12))
            .items_start()
            .children(parts);
        let first = (!none).then(|| ElementId::from("clipboard-paste-all"));
        let focus = self.task_panes.focus.clone();
        self.task_pane(PaneId::Clipboard, &focus, first, window, cx)
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.dialog_space(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_task_pane(window, cx);
            }))
    }

    /// A copy's row: a press pastes it, the button at its end takes it
    /// off the list.
    fn held_row(
        &self,
        i: usize,
        count: usize,
        id: u64,
        held: &Held,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let preview = held.preview();
        let paste = task_pane::button(
            ("clipboard-item", i),
            Access::new(Role::Button, format!("Paste {preview}")),
            Button::Subtle { on: false },
            cx,
            move |this, window, cx| this.paste_held(id, window, cx),
        )
        .flex_1()
        .min_w_0()
        .h_auto()
        .min_h(px(tokens::SPACE_32))
        .py(px(tokens::SPACE_4))
        .justify_start();
        let paste = match held {
            Held::Drawing(.., Some(image)) | Held::Picture(image, _) => {
                paste.child(img(image.clone()).h(px(PICTURE_H)).max_w_full())
            }
            _ => paste.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children(preview.lines().map(|line| {
                        div()
                            .w_full()
                            .truncate()
                            .child(SharedString::from(line.to_owned()))
                    })),
            ),
        };
        let delete = task_pane::button(
            ("clipboard-delete", i),
            Access::new(Role::Button, format!("Delete {preview}")),
            Button::Subtle { on: false },
            cx,
            move |_, _, cx| {
                cx.default_global::<Copies>()
                    .items
                    .retain(|(i, _)| *i != id);
                cx.refresh_windows();
            },
        )
        .flex_none()
        .size(px(24.))
        .child(icon("dismiss", tokens::ICON, colors::fg2()));
        Access::new(Role::ListItem, preview)
            .place(i, count)
            .apply(div().id(("clipboard-row", i)))
            .w_full()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_4))
            .border_b_1()
            .border_color(colors::stroke2())
            .child(paste)
            .child(delete)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, size};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("A1", "1"), ("A2", "=A1*2"), ("B1", "word"), ("C1", "7")] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(OfficeClipboard);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn copy(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, from: &str, to: &str) {
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(at(from), false);
                s.select(at(to), true);
            });
            wb.copy(false, cx);
        });
        vcx.run_until_parked();
    }

    fn input(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> Option<String> {
        wb.read_with(vcx, |wb, _| {
            wb.state
                .book
                .input(wb.state.sheet(), at(cell))
                .map(|i| i.to_string())
        })
    }

    /// The names of the copies listed, the newest first.
    fn listed() -> Vec<String> {
        let frame = seen::last_frame().into_iter();
        frame
            .filter(|a| a.role == Role::ListItem)
            .map(|a| a.label.to_string())
            .collect()
    }

    fn paste(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, nth: usize, to: &str) {
        wb.update_in(vcx, |wb, window, cx| {
            wb.apply(cx, |s| s.select(at(to), false));
            let id = copies(cx)[nth].0;
            wb.paste_held(id, window, cx);
        });
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn a_chart_is_pasted_again_as_a_chart(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(at("A1"), false);
                s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
            });
            wb.copy(false, cx);
        });
        vcx.run_until_parked();
        copy(&wb, vcx, "C1", "C1");
        assert_eq!(listed(), ["7", "Chart 1"]);
        paste(&wb, vcx, 1, "E5");
        let charts = |wb: &Workbook| {
            let is_chart =
                |d: &&zcel_core::Drawing| matches!(d.kind, zcel_core::DrawingKind::Chart(_));
            wb.state.drawings().filter(is_chart).count()
        };
        assert_eq!(wb.read_with(vcx, |wb, _| charts(wb)), 2);
        // All of them, in one step.
        wb.update_in(vcx, |wb, window, cx| wb.paste_all_held(window, cx));
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| charts(wb)), 3);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(wb.read_with(vcx, |wb, _| charts(wb)), 2);
    }

    #[gpui::test]
    fn each_copy_is_pasted_again_as_it_was(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        assert!(listed().is_empty());
        copy(&wb, vcx, "A1", "A2");
        copy(&wb, vcx, "B1", "B1");
        copy(&wb, vcx, "C1", "C1");
        assert_eq!(listed(), ["7", "word", "1\n2"]);
        // What the cells hold later is not what was copied.
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.set_cell(at("B1"), "changed").unwrap();
            });
        });
        paste(&wb, vcx, 2, "E5");
        paste(&wb, vcx, 1, "F5");
        paste(&wb, vcx, 0, "G5");
        assert_eq!(input(&wb, vcx, "E5").as_deref(), Some("1"));
        assert_eq!(input(&wb, vcx, "E6").as_deref(), Some("=E5*2"));
        assert_eq!(input(&wb, vcx, "F5").as_deref(), Some("word"));
        assert_eq!(input(&wb, vcx, "G5").as_deref(), Some("7"));
        // Into an entry goes the text.
        wb.update_in(vcx, |wb, window, cx| {
            wb.apply(cx, |s| {
                s.select(at("H1"), false);
                s.type_text("a ");
            });
            let id = copies(cx)[1].0;
            wb.paste_held(id, window, cx);
            wb.apply(cx, |s| {
                s.confirm(true);
            });
        });
        assert_eq!(input(&wb, vcx, "H1").as_deref(), Some("a word"));
    }

    #[gpui::test]
    fn all_are_pasted_one_under_the_other_in_one_step(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        copy(&wb, vcx, "A1", "A2");
        copy(&wb, vcx, "B1", "B1");
        wb.update_in(vcx, |wb, window, cx| {
            wb.apply(cx, |s| s.select(at("E5"), false));
            wb.paste_all_held(window, cx);
        });
        vcx.run_until_parked();
        let shown = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            ["E5", "E6", "E7"].map(|cell| input(wb, vcx, cell))
        };
        let pasted = ["1", "=E5*2", "word"].map(|s| Some(s.to_owned()));
        assert_eq!(shown(&wb, vcx), pasted);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert_eq!(shown(&wb, vcx), [None, None, None]);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.redo()));
        assert_eq!(shown(&wb, vcx), pasted);
        // Clear All, by the keyboard, leaves an empty list.
        vcx.dispatch_action(OfficeClipboard);
        vcx.dispatch_action(OfficeClipboard);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("tab space");
        vcx.run_until_parked();
        assert!(listed().is_empty());
    }

    #[test]
    fn the_last_twenty_four_are_kept() {
        let mut copies = Copies::default();
        for n in 0..30 {
            copies.add(Held::Text(n.to_string().into()));
        }
        assert_eq!(copies.items.len(), MOST);
        assert_eq!(copies.items[0].1.preview(), "29");
        assert_eq!(copies.items[MOST - 1].1.preview(), "6");
        // One past the weight is kept alone.
        copies.add(Held::Text("x".repeat(MOST_WEIGHT + 1).into()));
        assert_eq!(copies.items.len(), 1);
        // Cells hold their text three times: as copied, as input and as
        // value.
        let text = "x".repeat(1000);
        assert!(Clip::from_text(&text).weight() >= 3000);
    }
}
