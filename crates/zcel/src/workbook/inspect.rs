//! Inspect Document (File > Info): the kinds of thing a workbook may hold
//! that a reader does not see, each to be looked for or not, then what
//! was found of each, with Remove All for those that can go. The finding
//! is `zcel_core`'s (`book/inspect.rs`), the removing `state/inspect.rs`.

use gpui::accesskit::Role;
use gpui::{
    Context, Div, FocusHandle, ScrollHandle, SharedString, Window, actions, div, prelude::*, px,
};
use zcel_core::{InspectItem, PackageParts};

use super::a11y_shell::Access;
use super::templates::Source;
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, Workbook, colors, dialog};

actions!(zcel, [InspectDocument]);

/// Excel's dialog is 470 wide.
const DIALOG_W: f32 = 470.;
/// The title, the line under it, the buttons and the room around.
const REST_H: f32 = 160.;
const DIALOG_CONTEXT: &str = "InspectDialog";
const NOTE: &str = "The workbook\u{2019}s file changes when it is saved. Hidden worksheets, and \
                    headers and footers, can\u{2019}t be brought back with Undo.";

/// What became of an item that was looked for.
#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    /// What was found; nothing, when empty.
    Found(Vec<String>),
    Removed,
    /// It could not be removed, and why.
    Kept(String),
}

/// What was looked for, with what became of it.
type Results = Vec<(InspectItem, Outcome)>;

pub(super) struct Dialog {
    /// The kinds to look for.
    chosen: Vec<InspectItem>,
    results: Option<Results>,
}

pub(super) struct InspectUi {
    pub(super) dialog: Option<Dialog>,
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
    /// The Info page's list of what was found, and the revision of the
    /// workbook it was made of.
    summary: Option<(u64, Vec<String>)>,
}

impl InspectUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            summary: None,
        }
    }
}

impl Workbook {
    pub(super) fn inspect_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InspectDocument, window, cx| {
            if this.is_modal() || !this.state.commit() {
                cx.notify();
                return;
            }
            // Excel leaves Ink out to begin with.
            let chosen = InspectItem::ALL
                .into_iter()
                .filter(|item| *item != InspectItem::Ink)
                .collect();
            this.inspect_ui.dialog = Some(Dialog {
                chosen,
                results: None,
            });
            window.focus(&this.inspect_ui.focus, cx);
            cx.notify();
        }))
    }

    /// What the workbook's file holds that the book does not.
    fn package_parts(&self) -> PackageParts {
        let password = self.keys.file.as_ref();
        match self.save_source() {
            Some(Source::File(path)) => zcel_io::package_parts(&path, password),
            Some(Source::Package(package)) => zcel_io::package_parts_in(&package, password),
            None => PackageParts::default(),
        }
    }

    /// Works out what the Info page says the workbook holds, when it has
    /// changed since.
    pub(super) fn summarise_inspection(&mut self) {
        let revision = self.state.revision();
        if self
            .inspect_ui
            .summary
            .as_ref()
            .is_some_and(|(r, _)| *r == revision)
        {
            return;
        }
        let parts = self.package_parts();
        let found = InspectItem::ALL
            .into_iter()
            .filter(|item| !self.state.book.inspect(*item, &parts).is_empty())
            .map(|item| item.label().to_owned())
            .collect();
        self.inspect_ui.summary = Some((revision, found));
    }

    /// The Info page's words on what the workbook holds.
    pub(super) fn inspection_text(&self) -> String {
        match &self.inspect_ui.summary {
            Some((_, found)) if !found.is_empty() => format!(
                "Before you give this file to others, note that it holds: {}.",
                found.join("; ")
            ),
            _ => "Nothing was found in this workbook that a reader would not see.".to_owned(),
        }
    }

    fn close_inspect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inspect_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Looks for the kinds chosen.
    fn run_inspection(&mut self, cx: &mut Context<Self>) {
        let parts = self.package_parts();
        let book = &self.state.book;
        if let Some(dialog) = &mut self.inspect_ui.dialog {
            dialog.results = Some(
                InspectItem::ALL
                    .into_iter()
                    .filter(|item| dialog.chosen.contains(item))
                    .map(|item| (item, Outcome::Found(book.inspect(item, &parts))))
                    .collect(),
            );
        }
        cx.notify();
    }

    fn remove_inspected(&mut self, item: InspectItem, cx: &mut Context<Self>) {
        let mut removed = Ok(());
        self.apply(cx, |s| removed = s.remove_inspected(item));
        // Something may be left all the same, such as a sheet that
        // could not go.
        let left = self.state.book.inspect(item, &self.package_parts());
        let outcome = match removed {
            Err(why) => Outcome::Kept(why),
            Ok(()) if left.is_empty() => Outcome::Removed,
            Ok(()) => Outcome::Found(left),
        };
        let results = self
            .inspect_ui
            .dialog
            .as_mut()
            .and_then(|d| d.results.as_mut());
        if let Some(result) = results.and_then(|r| r.iter_mut().find(|(i, _)| *i == item)) {
            result.1 = outcome;
        }
        cx.notify();
    }

    fn inspect_choice(
        item: InspectItem,
        chosen: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_col()
            .child(div().flex().child(dialog::checkbox(
                item.label(),
                chosen,
                cx,
                move |this, _, cx| {
                    if let Some(dialog) = &mut this.inspect_ui.dialog {
                        if dialog.chosen.contains(&item) {
                            dialog.chosen.retain(|i| *i != item);
                        } else {
                            dialog.chosen.push(item);
                        }
                    }
                    cx.notify();
                },
            )))
            .child(
                div()
                    .pl(px(tokens::SPACE_24))
                    .text_color(colors::fg3())
                    .child(item.summary()),
            )
    }

    fn inspect_result(
        item: InspectItem,
        outcome: &Outcome,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (mark, text) = match outcome {
            Outcome::Found(found) if found.is_empty() => ("\u{2713}", "None found.".to_owned()),
            Outcome::Found(found) => {
                let mut text = found.join("; ");
                if !item.is_removable() {
                    text += ". zcel can\u{2019}t remove these for you.";
                }
                ("!", text)
            }
            Outcome::Removed => ("\u{2713}", "Removed.".to_owned()),
            Outcome::Kept(why) => ("!", why.clone()),
        };
        let removes = item.is_removable()
            && !matches!(outcome, Outcome::Removed)
            && !matches!(outcome, Outcome::Found(f) if f.is_empty());
        let label = item.label();
        // Its own id tells its button from the others'.
        div()
            .id(SharedString::from(format!("found {label}")))
            .flex()
            .gap(px(tokens::SPACE_8))
            .child(
                div()
                    .w(px(tokens::SPACE_12))
                    .flex_none()
                    .semibold()
                    .child(mark),
            )
            .child(
                Access::new(Role::Label, format!("{label}: {text}"))
                    .apply(div().id(SharedString::from(format!("inspected {label}"))))
                    .flex_1()
                    .min_w_0()
                    .child(div().semibold().child(label))
                    .child(
                        div()
                            .text_color(colors::fg3())
                            .child(SharedString::from(text)),
                    ),
            )
            .children(removes.then(|| {
                dialog::button("Remove All", cx, move |this, _, cx| {
                    this.remove_inspected(item, cx);
                })
                .flex_none()
            }))
    }

    pub(super) fn render_inspect(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let shown = self.inspect_ui.dialog.as_ref()?;
        // What the dialog has above and under its list.
        let high = f32::from(window.viewport_size().height) - self.bar_height();
        let high = (high - REST_H).max(120.);
        let scroll = &self.inspect_ui.scroll;
        let body = dialog::scrolling("inspect-list", scroll, high)
            .mt_2()
            .gap(px(tokens::SPACE_8));
        let (head, body, go) = dialog::scrolled(scroll, || match &shown.results {
            None => (
                "Choose what to look for, then choose Inspect.",
                body.children(
                    InspectItem::ALL
                        .map(|item| Self::inspect_choice(item, shown.chosen.contains(&item), cx)),
                ),
                "Inspect",
            ),
            Some(results) => (
                "What was found:",
                body.children(
                    results
                        .iter()
                        .map(|(item, outcome)| Self::inspect_result(*item, outcome, cx)),
                )
                .child(div().text_color(colors::fg3()).child(NOTE)),
                "Reinspect",
            ),
        });
        let panel = dialog::panel(
            "Document Inspector",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.inspect_ui.focus)
        .child(head)
        .child(body)
        .child(dialog::buttons([
            dialog::default_button(go, cx, |this, _, cx| this.run_inspection(cx)),
            dialog::button("Close", cx, Self::close_inspect),
        ]))
        .on_action(cx.listener(|this, _: &Confirm, _, cx| this.run_inspection(cx)))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_inspect(window, cx);
        }));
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
    use gpui::TestAppContext;
    use zcel_core::{Book, Note};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn each_thing_found_has_a_button_of_its_own(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_note(sheet, "A1".parse().unwrap(), Some(Note::new("n", None)));
        book.set_row_hidden(sheet, 3, true);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(InspectDocument);
        wb.update(vcx, |wb, cx| wb.run_inspection(cx));
        vcx.run_until_parked();
        let removes = || {
            let frame = seen::last_frame();
            frame.iter().filter(|a| a.label == "Remove All").count()
        };
        assert_eq!(removes(), 2);
        wb.update(vcx, |wb, cx| wb.remove_inspected(InspectItem::Comments, cx));
        vcx.run_until_parked();
        assert_eq!(removes(), 1);
    }

    #[gpui::test]
    fn what_is_found_is_listed_and_removed(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_note(sheet, "A1".parse().unwrap(), Some(Note::new("n", None)));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let said = || -> Vec<String> {
            seen::last_frame()
                .iter()
                .map(|a| a.label.to_string())
                .collect()
        };
        vcx.dispatch_action(InspectDocument);
        vcx.run_until_parked();
        let first = said();
        for item in InspectItem::ALL {
            assert!(first.iter().any(|s| s == item.label()), "{item:?}");
        }
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(
            said().iter().any(|s| s == "Comments: 1 note"),
            "{:?}",
            said()
        );
        wb.update(vcx, |wb, cx| wb.remove_inspected(InspectItem::Comments, cx));
        vcx.run_until_parked();
        assert!(said().iter().any(|s| s == "Comments: Removed."));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.inspect_ui.dialog.is_none()));
        wb.update(vcx, |wb, _| {
            wb.summarise_inspection();
            assert!(wb.inspection_text().starts_with("Nothing"));
            wb.state.undo();
            wb.summarise_inspection();
            assert!(wb.inspection_text().contains("Comments"));
        });
    }
}
