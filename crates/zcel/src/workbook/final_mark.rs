//! Mark as Final (File > Info): asks, marks the workbook and saves it.
//! While it is marked, a bar above the sheet says so and Edit Anyway
//! takes the mark off; what refuses changes is `state/final_mark.rs`. A
//! workbook whose file is digitally signed has the bar too, and is asked
//! about before its signatures go, by Edit Anyway or by a save.

use gpui::accesskit::Role;
use gpui::{Context, Div, PromptLevel, Window, actions, div, prelude::*, px};

use super::a11y_shell::Access;
use super::tokens::{self, TokenStyle};
use super::{Workbook, colors, dialog};
use crate::state::GridState;

actions!(zcel, [MarkAsFinal]);

/// Excel's message bar is 26.5 high.
const BAR_H: f32 = 27.;
const BAR_BUTTON_H: f32 = 21.;

impl Workbook {
    pub(super) fn final_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &MarkAsFinal, window, cx| {
            this.mark_as_final(window, cx);
        }))
    }

    /// Marks the workbook and saves it, once the person agrees; one that
    /// is marked loses the mark.
    pub(super) fn mark_as_final(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || self.modal_dialog_open() || !self.state.commit() {
            cx.notify();
            return;
        }
        if self.state.is_final() {
            self.edit_anyway(window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Info,
            "Mark this workbook as final and save it?",
            Some(
                "A final workbook opens to be read: it can\u{2019}t be changed until someone \
                 chooses Edit Anyway. The mark is a request, not protection.",
            ),
            &["OK", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let Ok(saved) = this.update_in(cx, |wb, window, cx| {
                wb.close_backstage(window, cx);
                wb.final_bar_closed = false;
                wb.apply(cx, |s| s.set_final(true));
                wb.save(false, window, cx)
            }) else {
                return;
            };
            if !saved.await {
                // Nothing was saved, so the workbook is not marked either.
                let _ = this.update(cx, |wb, cx| {
                    wb.apply(cx, |s| {
                        if s.is_final() {
                            s.undo();
                        }
                    });
                });
            }
        })
        .detach();
    }

    /// Whether Save has nothing to do and is disabled, as Excel has it in
    /// a workbook marked as final. One whose mark is not in its file yet
    /// (put back by Redo) can still be saved; Save As always can.
    pub(super) fn final_and_saved(&self) -> bool {
        self.state.is_final() && self.path.is_some() && !self.is_dirty()
    }

    /// Edit Anyway: the mark comes off, and the signatures once the person
    /// agrees.
    fn edit_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.is_signed() {
            self.apply(cx, |s| s.set_final(false));
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            "Editing will remove the signatures in this workbook. Do you want to continue?",
            Some(
                "A signature is over the file as it was signed. The file itself keeps its \
                 signatures until the workbook is saved over it.",
            ),
            &["Yes", "No"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if matches!(answer.await, Ok(0)) {
                let _ = this.update(cx, |wb, cx| wb.apply(cx, GridState::unsign));
            }
        })
        .detach();
    }

    /// The bar that says the workbook is final, until it is closed.
    pub(super) fn render_final_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.state.is_final() || self.final_bar_closed {
            return None;
        }
        let edit = dialog::button("Edit Anyway", cx, |this, window, cx| {
            this.edit_anyway(window, cx);
        });
        let close = dialog::button("Close", cx, |this, _, cx| {
            this.final_bar_closed = true;
            cx.notify();
        });
        let (title, text) = match self.state.is_signed() {
            true => (
                "Signed",
                "This workbook is digitally signed, and saving it removes the signatures. zcel \
                 does not check them.",
            ),
            false => (
                "Marked as Final",
                "An author has marked this workbook as final to discourage editing.",
            ),
        };
        Some(
            Access::new(Role::Alert, format!("{title}. {text}"))
                .apply(div().id("final-bar"))
                .h(px(BAR_H))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens::SPACE_12))
                .px(px(tokens::SPACE_12))
                .bg(colors::bg4())
                .border_b_1()
                .border_color(colors::stroke1())
                .type_body()
                .text_color(colors::fg1())
                .child(div().flex_none().semibold().child(title))
                .child(div().min_w_0().truncate().child(text))
                .child(edit.h(px(BAR_BUTTON_H)).flex_none())
                .child(div().flex_1())
                .child(close.h(px(BAR_BUTTON_H)).flex_none()),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::{Book, CellRef, DocProperties};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn said() -> Vec<String> {
        seen::last_frame()
            .iter()
            .map(|a| a.label.to_string())
            .collect()
    }

    #[gpui::test]
    fn a_final_workbook_says_so_until_it_is_edited_anyway(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        book.set_properties(DocProperties {
            is_final: true,
            ..DocProperties::default()
        });
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        let bar = |said: &[String]| said.iter().any(|s| s.starts_with("Marked as Final. "));
        assert!(bar(&said()), "{:?}", said());
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let first = CellRef::new(0, 0);
        assert!(wb.read_with(vcx, |wb, _| wb.state.input(first).is_none()));
        vcx.dispatch_action(MarkAsFinal);
        vcx.run_until_parked();
        assert!(!bar(&said()));
        assert!(!wb.read_with(vcx, |wb, _| wb.state.is_final()));
    }

    #[gpui::test]
    fn a_final_workbook_is_neither_calculated_nor_saved_again(cx: &mut TestAppContext) {
        let mut book = Book::new();
        book.set_properties(DocProperties {
            is_final: true,
            ..DocProperties::default()
        });
        let sheet = book.first_sheet();
        let at = CellRef::new(0, 0);
        book.set_input(sheet, at, "=RAND()").unwrap();
        let file = std::path::PathBuf::from("final.xlsx");
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, Some(file), None, cx));
        let shown = |wb: &Workbook| wb.state.book.get(sheet, at).cloned();
        let before = wb.read_with(vcx, |wb, _| shown(wb));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, crate::state::GridState::calculate_now);
            wb.update(cx, crate::state::GridState::calculate_all);
            assert!(wb.final_and_saved());
            assert!(!wb.control_enabled(crate::workbook::shell_keys::Control::Save));
        });
        assert_eq!(wb.read_with(vcx, |wb, _| shown(wb)), before);
        wb.update_in(vcx, |wb, window, cx| {
            wb.edit_anyway(window, cx);
            assert!(!wb.final_and_saved());
            wb.update(cx, crate::state::GridState::calculate_now);
        });
        assert_ne!(wb.read_with(vcx, |wb, _| shown(wb)), before);
    }

    #[gpui::test]
    fn a_save_that_is_cancelled_leaves_no_mark(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(MarkAsFinal);
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.state.is_final()));
        vcx.simulate_new_path_selection(|_| None);
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.state.is_final()));
    }

    fn signed_book() -> Book {
        let mut book = Book::new();
        book.set_input(book.first_sheet(), CellRef::new(0, 0), "1")
            .unwrap();
        book.set_signed(true);
        book
    }

    #[gpui::test]
    fn signatures_go_only_when_someone_agrees(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let file = std::path::PathBuf::from("signed.xlsx");
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(signed_book(), Some(file), None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        assert!(said().iter().any(|s| s.starts_with("Signed. ")));
        let is_signed =
            |vcx: &gpui::VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.is_signed());
        for (answer, signed) in [("No", true), ("Yes", false)] {
            vcx.dispatch_action(MarkAsFinal);
            vcx.run_until_parked();
            assert!(vcx.has_pending_prompt() && is_signed(vcx));
            vcx.simulate_prompt_answer(answer);
            vcx.run_until_parked();
            assert_eq!(is_signed(vcx), signed);
        }
        assert!(!said().iter().any(|s| s.starts_with("Signed. ")));
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let first = CellRef::new(0, 0);
        let input = wb.read_with(vcx, |wb, _| wb.state.input(first).map(|i| i.to_string()));
        assert_eq!(input.as_deref(), Some("5"));
    }

    /// Save As asks before it writes a file without them.
    #[gpui::test]
    fn a_save_of_a_signed_workbook_asks_first(cx: &mut TestAppContext) {
        let folder = crate::test_folder::Folder::new("signed");
        let file = folder.join("Copy.xlsx");
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(signed_book(), None, None, cx));
        for (answer, saved) in [("No", false), ("Yes", true)] {
            let task = wb.update_in(vcx, |wb, window, cx| wb.save_to(file.clone(), window, cx));
            vcx.run_until_parked();
            assert!(vcx.has_pending_prompt());
            vcx.simulate_prompt_answer(answer);
            vcx.run_until_parked();
            assert_eq!(gpui::block_on(task), saved);
            assert_eq!(file.exists(), saved);
            assert_eq!(wb.read_with(vcx, |wb, _| wb.state.is_signed()), !saved);
        }
    }

    /// The parts of a package.
    fn parts(path: &std::path::Path) -> Vec<(String, Vec<u8>)> {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let count = zip.len();
        let part = |i| {
            let mut file = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut bytes).unwrap();
            (file.name().unwrap().into_owned(), bytes)
        };
        (0..count).map(part).collect()
    }

    /// A workbook at `path` whose file claims a signature.
    fn sign(path: &std::path::Path) {
        const KIND: &str =
            "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature";
        let book = Book::new();
        zcel_io::save(&book, book.first_sheet(), path).unwrap();
        let mut all = parts(path);
        for (name, bytes) in &mut all {
            if name == "_rels/.rels" {
                let text = String::from_utf8(bytes.clone()).unwrap();
                let origin = format!(
                    r#"<Relationship Id="rIdSig" Type="{KIND}/origin" Target="_xmlsignatures/origin.sigs"/></Relationships>"#
                );
                *bytes = text.replace("</Relationships>", &origin).into_bytes();
            }
        }
        let rels = format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{KIND}/signature" Target="sig1.xml"/></Relationships>"#
        );
        for (name, text) in [
            ("origin.sigs", ""),
            ("_rels/origin.sigs.rels", &*rels),
            ("sig1.xml", "<Signature/>"),
        ] {
            all.push((format!("_xmlsignatures/{name}"), text.as_bytes().to_vec()));
        }
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, bytes) in all {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(name, options).unwrap();
            std::io::Write::write_all(&mut zip, &bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    /// The bar of the file before, closed, does not keep the next one's
    /// away: nothing else says that it is signed.
    #[gpui::test]
    fn a_signed_file_says_so_in_a_window_whose_bar_was_closed(cx: &mut TestAppContext) {
        let folder = crate::test_folder::Folder::new("signed-bar");
        let file = folder.join("Signed.xlsx");
        sign(&file);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.final_bar_closed = true;
            wb.load_in_place(file.clone(), window, cx);
        });
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.state.is_signed()));
        assert!(said().iter().any(|s| s.starts_with("Signed. ")));
    }

    /// A password is a change to save, which would take the signatures.
    #[gpui::test]
    fn a_signed_workbook_is_given_no_password(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(signed_book(), None, None, cx));
        wb.update(vcx, |wb, cx| {
            assert!(
                wb.set_password(zcel_io::Password::new("k".to_owned()), cx)
                    .is_err()
            );
            assert!(!wb.is_encrypted() && !wb.is_dirty());
        });
    }

    /// Changes recovered belong to a file that is still signed, which a
    /// save over it asks about.
    #[gpui::test]
    fn recovered_changes_to_a_signed_file_ask_before_they_are_saved(cx: &mut TestAppContext) {
        let folder = crate::test_folder::Folder::new("signed-recovered");
        let (file, copy) = (folder.join("Signed.xlsx"), folder.join("copy.xlsx"));
        sign(&file);
        let before = std::fs::read(&file).unwrap();
        let book = Book::new();
        zcel_io::save(&book, book.first_sheet(), &copy).unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.restoring = Some((Some(file.clone()), copy.clone()));
            wb.load_in_place(copy.clone(), window, cx);
        });
        vcx.run_until_parked();
        for (answer, saved) in [("No", false), ("Yes", true)] {
            let task = wb.update_in(vcx, |wb, window, cx| wb.save(false, window, cx));
            vcx.run_until_parked();
            assert!(vcx.has_pending_prompt(), "{answer}");
            vcx.simulate_prompt_answer(answer);
            vcx.run_until_parked();
            assert_eq!(gpui::block_on(task), saved);
            assert_eq!(std::fs::read(&file).unwrap() == before, !saved);
        }
        assert!(!wb.read_with(vcx, |wb, _| wb.state.is_signed()));
    }

    /// Whatever the ribbon runs, its menus and the default button of the
    /// dialogs it opens included, a final workbook saves as it was.
    #[gpui::test]
    fn nothing_on_the_ribbon_changes_a_final_workbook(cx: &mut TestAppContext) {
        // These open windows or files, are the mark itself, or are let be
        // as in Excel: panes freeze.
        const APART: [&str; 6] = [
            "NewWindow",
            "Print",
            "Save",
            "Open",
            "MarkAsFinal",
            "Freeze",
        ];
        // What else there is to do to a chart that is selected.
        const ON_CHART: [&str; 4] = ["home.", "page_layout.arrange", "chart_", "review."];
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..6 {
            for col in 0..3 {
                let text = match row {
                    0 => format!("h{col}"),
                    _ => (row * 7 % 5 + col).to_string(),
                };
                book.set_input(sheet, CellRef::new(row, col), &text)
                    .unwrap();
            }
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let range = zcel_core::CellRange::new(CellRef::new(0, 0), CellRef::new(5, 2));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.insert_table(range, true).unwrap();
                s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
                s.set_final(true);
            });
        });
        let marked = wb.read_with(vcx, |wb, _| wb.state.book.clone());
        let folder = crate::test_folder::Folder::new("final");
        let file = folder.join("Book.xlsx");
        let saved = |book: &Book| {
            zcel_io::save(book, sheet, &file).unwrap();
            let parts = crate::workbook::integration_tests::undated_parts_of(&file);
            let _ = std::fs::remove_file(&file);
            parts
        };
        let was = saved(&marked);
        assert!(was["docProps/custom.xml"].contains("_MarkAsFinal"));
        let as_marked = |book: &Book| saved(book) == was;
        let chart = wb.read_with(vcx, |wb, _| wb.state.drawings().next().map(|d| d.id));
        let mut changed = Vec::new();
        for on_chart in [false, true] {
            // Of one control's like actions (a colour, a function) the first
            // stands for all.
            let mut tried = std::collections::HashSet::new();
            for (id, action) in crate::ribbon::group_off::every_action() {
                let name = action.name();
                if APART.iter().any(|a| name.contains(a))
                    || on_chart && !ON_CHART.iter().any(|tab| id.starts_with(tab))
                    || !tried.insert((id, name))
                {
                    continue;
                }
                let revision = wb.update(vcx, |wb, cx| {
                    wb.update(cx, |s| {
                        s.select(CellRef::new(1, 1), false);
                        s.select_drawing(chart.filter(|_| on_chart));
                    });
                    wb.state.revision()
                });
                vcx.update(|window, cx| window.dispatch_action(action, cx));
                vcx.run_until_parked();
                if wb.read_with(vcx, |wb, _| wb.is_modal()) {
                    vcx.simulate_keystrokes("enter");
                }
                vcx.simulate_keystrokes("escape escape");
                vcx.run_until_parked();
                if wb.read_with(vcx, |wb, _| wb.state.revision()) != revision
                    && !wb.read_with(vcx, |wb, _| as_marked(&wb.state.book))
                {
                    changed.push(format!("{id}: {name}"));
                    wb.update(vcx, |wb, cx| {
                        wb.update(cx, |s| s.book = marked.clone());
                    });
                }
            }
        }
        assert!(changed.is_empty(), "{changed:#?}");
    }
}
