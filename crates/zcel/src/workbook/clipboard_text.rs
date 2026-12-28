//! The text a copy of cells puts on the system clipboard for other
//! programs. GPUI puts text there as it is and cannot be asked for it
//! later, so the text of a large copy is made on another thread: until it
//! is there, the clipboard holds an empty text with the copy's mark, and
//! no longer what was copied before. The text takes its place only while
//! the mark is still there: another program may have copied by then.
//!
//! Nothing pasted in zcel waits for it, but into the text of an entry or a
//! field. Quitting waits, so that a copy outlives zcel as it did.

use std::time::Duration;

use gpui::{App, ClipboardItem, Global, Subscription};

use crate::state::Clip;

/// Another program has the clipboard to itself while it reads it, as
/// programs that keep what is copied do at every change: how often it is
/// tried again, and after how long.
const TRIES: u32 = 40;
const PAUSE: Duration = Duration::from_millis(50);

/// The large copy whose text is being made.
struct Making {
    clip: Option<Clip>,
    _quit: Subscription,
}

impl Global for Making {}

/// What tells `clip` on the clipboard, in every window. Another zcel
/// counts its copies too.
pub(super) fn mark(clip: &Clip) -> String {
    format!("cells {} {}", std::process::id(), clip.id)
}

/// What the mark of a copy ends with while its text is made.
const UNFINISHED: &str = " unfinished";

/// Whether the clipboard's `item` is a copy of cells whose text its zcel
/// has not made yet.
pub(super) fn is_unfinished(item: &ClipboardItem) -> bool {
    item.metadata().is_some_and(|m| m.ends_with(UNFINISHED))
}

/// The mark of the clipboard's `item`, the same before its text is made
/// and after.
pub(super) fn mark_on(item: &ClipboardItem) -> Option<&str> {
    let mark = item.metadata()?;
    Some(mark.strip_suffix(UNFINISHED).unwrap_or(mark))
}

/// Whether the clipboard's `item` is `clip`, whatever its text.
pub(super) fn is_marked(item: &ClipboardItem, clip: &Clip) -> bool {
    mark_on(item).is_some_and(|m| m == mark(clip))
}

fn put(text: &str, mark: String, cx: &mut App) {
    let item = ClipboardItem::new_string_with_metadata(text.to_owned(), mark);
    cx.write_to_clipboard(item);
}

/// Puts `clip` on the system clipboard: at once, or a large one's text as
/// soon as it is made.
pub(super) fn copy_out(clip: &Clip, cx: &mut App) {
    if let Some(text) = clip.text_made() {
        put(text, mark(clip), cx);
        return;
    }
    put("", mark(clip) + UNFINISHED, cx);
    let (id, making) = (clip.id, clip.clone());
    match cx.has_global::<Making>() {
        true => cx.global_mut::<Making>().clip = Some(clip.clone()),
        false => {
            let quit = cx.on_app_quit(|cx| {
                for _ in 0..TRIES / 4 {
                    if finish(cx) {
                        break;
                    }
                    std::thread::sleep(PAUSE);
                }
                async {}
            });
            cx.set_global(Making {
                clip: Some(clip.clone()),
                _quit: quit,
            });
        }
    }
    cx.spawn(async move |cx| {
        let work = cx.background_executor().clone();
        let text = making.clone();
        work.spawn(async move {
            text.text();
        })
        .await;
        for _ in 0..TRIES {
            let done = cx.update(|cx| {
                let still = cx.global::<Making>().clip.as_ref();
                still.is_none_or(|c| c.id != id) || finish(cx)
            });
            if done {
                break;
            }
            work.timer(PAUSE).await;
        }
        // The Office Clipboard shows how it starts.
        cx.update(|cx| cx.refresh_windows());
        // The rest of the copy is made too, and lets go of the book.
        work.spawn(async move { making.prepare() }).await;
    })
    .detach();
}

/// Has the text of the last copy on the clipboard now, waiting for it, if
/// the copy is still there. `false` when the clipboard could not be read or
/// written, so that it is to be tried again.
pub(super) fn finish(cx: &mut App) -> bool {
    if !cx.has_global::<Making>() {
        return true;
    }
    let Some(clip) = cx.global::<Making>().clip.clone() else {
        return true;
    };
    let on_it = |cx: &App| cx.read_from_clipboard();
    let Some(item) = on_it(cx) else {
        return false;
    };
    if is_marked(&item, &clip) {
        put(clip.text(), mark(&clip), cx);
        if on_it(cx).is_none_or(|item| is_marked(&item, &clip) && is_unfinished(&item)) {
            return false;
        }
    }
    cx.global_mut::<Making>().clip = None;
    true
}

/// The text on the clipboard, for an entry or a field.
pub(super) fn text_on_clipboard(cx: &mut App) -> Option<String> {
    finish(cx);
    cx.read_from_clipboard().and_then(|item| item.text())
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::state::PasteSpecial;
    use crate::workbook::{Workbook, key_bindings};

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    /// Numbers in A1:C100, which are copied, and the text they make not
    /// made yet.
    fn copied(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..100 {
            for col in 0..3 {
                let input = (row * 3 + col).to_string();
                book.set_input(sheet, CellRef::new(row, col), &input)
                    .unwrap();
            }
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        vcx.write_to_clipboard(ClipboardItem::new_string("before".to_owned()));
        wb.update(vcx, |wb, cx| {
            wb.state.go_to_reference("A1:C100").unwrap();
            wb.copy(false, cx);
        });
        (wb, vcx)
    }

    fn text(vcx: &mut VisualTestContext) -> Option<String> {
        vcx.read_from_clipboard().and_then(|item| item.text())
    }

    fn paste(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, to: &str) {
        wb.update(vcx, |wb, cx| {
            wb.state.select(at(to), false);
            wb.paste_with(PasteSpecial::default(), cx);
        });
    }

    fn input(wb: &Entity<Workbook>, vcx: &VisualTestContext, cell: &str) -> Option<String> {
        wb.read_with(vcx, |wb, _| {
            wb.state.input(at(cell)).map(|i| i.into_owned())
        })
    }

    #[gpui::test]
    fn the_text_comes_when_it_is_made(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        // What was there before is no more, and nothing stands for the
        // copy but its mark.
        assert_eq!(text(vcx), None);
        // Pasted here it is all there, and repeated once the text is too.
        paste(&wb, vcx, "E1");
        assert_eq!(input(&wb, vcx, "G100").as_deref(), Some("299"));
        assert_eq!(text(vcx), None);
        vcx.run_until_parked();
        let whole = text(vcx).unwrap();
        assert!(whole.starts_with("0\t1\t2\n3\t4\t5\n") && whole.ends_with("\t299"));
        wb.update(vcx, |wb, _| wb.state.select(at("I1"), false));
        vcx.simulate_keystrokes("f4");
        assert_eq!(input(&wb, vcx, "K100").as_deref(), Some("299"));
    }

    #[gpui::test]
    fn the_text_is_of_the_cells_as_they_were_copied(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.set_cell(at("A1"), "changed").unwrap();
            });
        });
        paste(&wb, vcx, "E1");
        assert_eq!(input(&wb, vcx, "E1").as_deref(), Some("0"));
        vcx.run_until_parked();
        assert!(text(vcx).unwrap().starts_with("0\t1\t2\n"));
    }

    #[gpui::test]
    fn what_another_program_copied_meanwhile_stays(cx: &mut TestAppContext) {
        let (_, vcx) = copied(cx);
        vcx.write_to_clipboard(ClipboardItem::new_string("theirs".to_owned()));
        vcx.run_until_parked();
        assert_eq!(text(vcx).as_deref(), Some("theirs"));
    }

    /// Another zcel's copy whose text is not made yet is not taken for the
    /// one made here before it.
    #[gpui::test]
    fn an_unfinished_copy_of_another_zcel_is_not_ours(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        vcx.run_until_parked();
        let theirs = "cells 0 1".to_owned();
        vcx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            String::new(),
            theirs.clone() + UNFINISHED,
        ));
        paste(&wb, vcx, "E1");
        assert_eq!(input(&wb, vcx, "E1"), None);
        wb.read_with(vcx, |wb, _| {
            let said = wb.notice.as_ref().unwrap();
            assert!(said.text.contains("again in a moment"), "{}", said.text);
        });
        let item = ClipboardItem::new_string_with_metadata("7\t8".to_owned(), theirs);
        vcx.write_to_clipboard(item);
        paste(&wb, vcx, "E1");
        assert_eq!(input(&wb, vcx, "F1").as_deref(), Some("8"));
    }

    /// Files copied in another program are not our cells.
    #[gpui::test]
    fn files_copied_since_are_not_the_cells_copied_before(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        vcx.run_until_parked();
        let files = gpui::ExternalPaths(vec![std::path::PathBuf::from("a.txt")].into());
        vcx.write_to_clipboard(ClipboardItem {
            entries: vec![gpui::ClipboardEntry::ExternalPaths(files)],
        });
        paste(&wb, vcx, "E1");
        assert_ne!(input(&wb, vcx, "E1").as_deref(), Some("0"));
        assert_eq!(input(&wb, vcx, "F1"), None);
    }

    /// The sheet it was copied from is deleted and the text is all there.
    #[gpui::test]
    fn the_text_outlives_its_sheet(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                let sheet = s.sheet();
                s.add_sheet();
                assert_ne!(s.sheet(), sheet);
                s.switch_sheet(sheet);
                s.remove_sheet().unwrap();
            });
        });
        vcx.run_until_parked();
        assert!(text(vcx).unwrap().starts_with("0\t1\t2\n"));
    }

    /// Cut cells pasted before their text is made have moved, once.
    #[gpui::test]
    fn a_large_cut_moves_once(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        wb.update(vcx, |wb, cx| {
            wb.state.go_to_reference("A1:C100").unwrap();
            wb.copy(true, cx);
        });
        paste(&wb, vcx, "E1");
        assert_eq!(input(&wb, vcx, "A100"), None);
        assert_eq!(input(&wb, vcx, "G100").as_deref(), Some("299"));
        vcx.run_until_parked();
        assert!(text(vcx).unwrap().starts_with("0\t1\t2\n"));
    }

    #[gpui::test]
    fn the_last_of_two_copies_is_the_one_there(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        wb.update(vcx, |wb, cx| {
            wb.state.go_to_reference("B1:C100").unwrap();
            wb.copy(false, cx);
        });
        vcx.run_until_parked();
        assert!(text(vcx).unwrap().starts_with("1\t2\n4\t5\n"));
    }

    #[gpui::test]
    fn quitting_leaves_the_text_behind(cx: &mut TestAppContext) {
        let (_, vcx) = copied(cx);
        assert_eq!(text(vcx), None);
        let app: &mut TestAppContext = vcx;
        app.update(|cx| cx.shutdown());
        assert!(text(vcx).unwrap().starts_with("0\t1\t2\n"));
    }

    #[gpui::test]
    fn an_entry_gets_the_text_at_once(cx: &mut TestAppContext) {
        let (wb, vcx) = copied(cx);
        wb.update(vcx, |wb, _| {
            wb.state.select(at("M1"), false);
            wb.state.type_text("x");
        });
        wb.update(vcx, |wb, cx| wb.paste_with(PasteSpecial::default(), cx));
        let typed = wb.read_with(vcx, |wb, _| {
            wb.state.editor().map(|e| e.buffer.text().to_owned())
        });
        assert!(typed.unwrap().starts_with("x0\t1\t2\n3"));
    }
}
