//! The Compatibility Checker (File > Info): what earlier versions of
//! Excel lose of the workbook, the sheets it is on and how often, with a
//! way to its first cell. The checking is `zcel_core`'s
//! (`book/compatibility.rs`).

use gpui::accesskit::Role;
use gpui::{
    Context, Div, FocusHandle, ScrollHandle, SharedString, Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRef, CompatFeature, CompatIssue, ExcelVersion, Found, SheetId};

use super::a11y_shell::Access;
use super::tokens;
use super::{Cancel, Confirm, Workbook, colors, dialog};

actions!(zcel, [CheckCompatibility]);

/// Excel's dialog is 463 wide.
const DIALOG_W: f32 = 463.;
/// The title, the lines and versions under it, the button and the room
/// around.
const REST_H: f32 = 270.;
const DIALOG_CONTEXT: &str = "CompatibilityDialog";

pub(super) struct CompatibilityUi {
    /// What was found as the dialog opened, while it is open.
    pub(super) dialog: Option<Vec<CompatIssue>>,
    /// The versions whose losses show; kept for the next time.
    versions: Vec<ExcelVersion>,
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
}

impl CompatibilityUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            versions: ExcelVersion::ALL.to_vec(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }
}

/// Those of `versions` that lack `feature`, as the dialog names them;
/// `None` when they all have it.
fn affected(feature: CompatFeature, versions: &[ExcelVersion]) -> Option<String> {
    let names: Vec<&str> = ExcelVersion::ALL
        .into_iter()
        .filter(|v| *v <= feature.until() && versions.contains(v))
        .map(ExcelVersion::label)
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

impl Workbook {
    pub(super) fn compatibility_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &CheckCompatibility, window, cx| {
            if this.is_modal() || !this.state.commit() {
                cx.notify();
                return;
            }
            this.compatibility_ui.dialog = Some(this.state.book.compatibility_issues());
            window.focus(&this.compatibility_ui.focus, cx);
            cx.notify();
        }))
    }

    fn close_compatibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compatibility_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Goes to the first cell of an issue, and closes the dialog.
    fn find_issue(
        &mut self,
        (sheet, at): (SheetId, CellRef),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_compatibility(window, cx);
        self.apply(cx, |s| {
            s.go_to(Found { sheet, at });
        });
    }

    fn compat_feature(
        &self,
        feature: CompatFeature,
        issues: &[CompatIssue],
        versions: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let places = issues.iter().filter(|i| i.feature == feature).map(|issue| {
            let sheet = self.state.book.sheet_name(issue.sheet);
            let times = if issue.count == 1 {
                "1 occurrence".to_owned()
            } else {
                format!("{} occurrences", issue.count)
            };
            let text = SharedString::from(format!("\u{2018}{sheet}\u{2019}: {times}"));
            let to = issue.at.map(|at| (issue.sheet, at));
            // Its own id tells its button from the others'.
            div()
                .id(SharedString::from(format!("at {feature:?} {sheet}")))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    Access::new(Role::Label, text.clone())
                        .apply(div().id(SharedString::from(format!("{feature:?} {sheet}"))))
                        .child(text),
                )
                .children(to.map(|to| {
                    dialog::button("Find", cx, move |this, window, cx| {
                        this.find_issue(to, window, cx);
                    })
                }))
        });
        div()
            .mt_2()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .child(
                Access::new(
                    Role::Label,
                    format!("{} Affects {versions}", feature.summary()),
                )
                .apply(div().id(SharedString::from(format!("{feature:?}"))))
                .child(feature.summary())
                .child(
                    div()
                        .text_color(colors::fg3())
                        .child(SharedString::from(format!("Affects {versions}"))),
                ),
            )
            .children(places)
    }

    pub(super) fn render_compatibility(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let issues = self.compatibility_ui.dialog.as_ref()?;
        let shown_for = &self.compatibility_ui.versions;
        let mut features: Vec<(CompatFeature, String)> = issues
            .iter()
            .filter_map(|i| Some((i.feature, affected(i.feature, shown_for)?)))
            .collect();
        features.dedup();
        let versions = div()
            .mt_2()
            .flex()
            .flex_wrap()
            .gap_x(px(tokens::SPACE_16))
            .children(ExcelVersion::ALL.map(|version| {
                let on = shown_for.contains(&version);
                dialog::checkbox(version.label(), on, cx, move |this, _, cx| {
                    let shown = &mut this.compatibility_ui.versions;
                    if shown.contains(&version) {
                        shown.retain(|v| *v != version);
                    } else {
                        shown.push(version);
                    }
                    cx.notify();
                })
            }));
        let head = if features.is_empty() {
            "The versions chosen have all that this workbook uses."
        } else {
            "This workbook uses features that earlier versions of Excel do not have. They may be \
             lost or work less well when it is opened there."
        };
        let part = |name: &'static str, significant: bool, cx: &mut Context<Self>| {
            let list: Vec<Div> = features
                .iter()
                .filter(|(f, _)| f.is_significant() == significant)
                .map(|(f, versions)| self.compat_feature(*f, issues, versions, cx))
                .collect();
            (!list.is_empty()).then(|| div().child(dialog::section(name)).children(list))
        };
        // What the dialog has above and under its list.
        let high = f32::from(window.viewport_size().height) - self.bar_height();
        let high = (high - REST_H).max(120.);
        let scroll = &self.compatibility_ui.scroll;
        let list = dialog::scrolled(scroll, || {
            dialog::scrolling("compatibility-list", scroll, high)
                .children(part("Significant loss of functionality", true, cx))
                .children(part("Minor loss of fidelity", false, cx))
        });
        let panel = dialog::panel(
            "Compatibility Checker",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.compatibility_ui.focus)
        .child(
            Access::new(Role::Label, head)
                .apply(div().id("compatibility-head"))
                .child(head),
        )
        .child(div().mt_2().child("Versions to show:"))
        .child(versions)
        .child(list)
        .child(dialog::buttons([dialog::default_button(
            "OK",
            cx,
            Self::close_compatibility,
        )]))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.close_compatibility(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_compatibility(window, cx);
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
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[test]
    fn a_feature_affects_the_versions_before_it() {
        let all = ExcelVersion::ALL;
        assert_eq!(
            affected(CompatFeature::Sparklines, &all).as_deref(),
            Some("Excel 97-2003, Excel 2007")
        );
        assert_eq!(
            affected(CompatFeature::Sparklines, &[ExcelVersion::V2019]),
            None
        );
    }

    #[gpui::test]
    fn the_dialog_lists_the_issues_and_finds_a_cell(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(Some("Two"), None).unwrap();
        let at = "C4".parse().unwrap();
        book.set_input(second, at, "=IFERROR(A1,1)").unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(CheckCompatibility);
        vcx.run_until_parked();
        let said: Vec<String> = seen::last_frame()
            .iter()
            .map(|a| a.label.to_string())
            .collect();
        for line in ["\u{2018}Two\u{2019}: 1 occurrence", "Find", "Excel 2013"] {
            assert!(said.iter().any(|s| s == line), "{line} in {said:?}");
        }
        assert!(said.iter().any(|s| s.ends_with("Affects Excel 97-2003")));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                assert_eq!(wb.state.sheet(), first);
                wb.find_issue((second, at), window, cx);
            });
        });
        wb.read_with(vcx, |wb, _| {
            assert_eq!((wb.state.sheet(), wb.state.active()), (second, at));
            assert!(wb.compatibility_ui.dialog.is_none());
        });
    }
}
