//! Calculations that last longer than a moment. The commands that change
//! cells or ask for a calculation give it [`MOMENT`] where the window is
//! drawn, in which nearly every one ends and nothing is seen of it. What
//! it leaves is worked out in a copy of the book on another thread (see
//! `docs/architecture.md`, "Long calculations"), and put in place when it
//! is done, unless the workbook has changed since: then it starts again
//! from what there is.
//!
//! Meanwhile the status bar says how far it is, the sheet can be looked at,
//! selected on and typed in, and every other command waits. An entry being
//! typed makes it pause, with what it has done put in place. Esc ends it:
//! the status bar says "Calculate", and F9 or the next change goes on.
//!
//! The first of a workbook's windows does it for all of them.

use std::time::Duration;

use gpui::{Context, SharedString, Task, Window};
use zcel_core::{Book, CalcRun, calc_threads};

use super::Workbook;
use super::document::Notice;
use crate::state::GridState;

/// How long a calculation may keep the window waiting.
#[cfg(not(test))]
const MOMENT: Duration = Duration::from_millis(300);
/// How often the status bar says anew how far one is.
const TICK: Duration = Duration::from_millis(200);

/// One under way on another thread. Dropped, it ends.
pub(super) struct Calculating {
    run: CalcRun,
    /// Of the state it is of. Once that is another one, nothing it finds is
    /// used.
    revision: u64,
    /// Set by Esc to the state it was pressed at: what is left of that one
    /// is not to be gone on with.
    ended: Option<u64>,
    /// Whether it lasted long enough to be told of.
    told: bool,
    _tasks: [Task<()>; 2],
}

impl Drop for Calculating {
    fn drop(&mut self) {
        self.run.stop();
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct TestMoment(Duration);

#[cfg(test)]
impl gpui::Global for TestMoment {}

/// Every calculation goes on beside the window from here on.
#[cfg(test)]
pub(super) fn all_last_long(cx: &mut gpui::App) {
    cx.set_global(TestMoment(Duration::ZERO));
}

/// In tests calculations have all the time they take, unless one sets a
/// moment: how fast the machine is decides nothing.
fn moment(cx: &gpui::App) -> Option<Duration> {
    #[cfg(test)]
    return cx.try_global::<TestMoment>().map(|m| m.0);
    #[cfg(not(test))]
    {
        let _ = cx;
        Some(MOMENT)
    }
}

/// What bounds the calculation a command starts, which goes on after it.
pub(super) fn command_run(cx: &gpui::App) -> Option<CalcRun> {
    moment(cx).map(CalcRun::lasting)
}

impl Workbook {
    /// Whether commands wait for a calculation. One stopped with Esc keeps
    /// nothing waiting.
    pub(super) fn is_calculating(&self) -> bool {
        self.state.book.has_calculation_left()
    }

    /// Whether the bars and the grid's buttons take no press for that. In
    /// an entry, for which it pauses, they are at hand.
    pub(super) fn calculation_holds(&self) -> bool {
        self.is_calculating() && self.state.editor().is_none()
    }

    /// [`Workbook::update`] for commands that read no values of cells but
    /// those they are about, and so need not wait for a calculation. One
    /// they start is shown and can be stopped when it lasts.
    pub(super) fn update_at_once(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState),
    ) {
        if self.is_held() {
            return;
        }
        self.finish_crop(cx);
        let run = command_run(cx);
        self.apply(cx, |s| match run {
            Some(run) => run.watch(|| f(s)),
            None => f(s),
        });
    }

    /// The same for one that does wait for a calculation under way.
    pub(super) fn update_in_a_moment(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState),
    ) {
        if !self.is_calculating() {
            self.update_at_once(cx, f);
        }
    }

    /// Goes on with what a calculation left, or pauses for an entry.
    /// Called after everything that may have changed either.
    pub(super) fn settle_calculation(&mut self, cx: &mut Context<Self>) {
        let typing = self.state.editor().is_some();
        if let Some(calculating) = &self.calculating {
            // It begins again when it has ended.
            if typing || calculating.revision != self.state.revision() {
                calculating.run.stop();
            }
            return;
        }
        if typing
            || self.loading.is_some()
            || !self.is_calculating()
            || !self.leads_siblings()
            || self.state.is_previewing_theme()
        {
            return;
        }
        let was = self.state.book.clone();
        let revision = self.state.revision();
        let run = CalcRun::new();
        #[cfg(test)]
        let held = cx.background_executor().timer(tests::HELD);
        let work = cx.background_executor().spawn({
            let run = run.clone();
            async move {
                #[cfg(test)]
                held.await;
                let mut book = was.clone();
                run.watch(|| book.go_on_calculating());
                (was, book)
            }
        });
        let work = cx.spawn(async move |this, cx| {
            let (was, book) = work.await;
            let _ = this.update(cx, |wb, cx| wb.calculated(revision, was, book, cx));
        });
        let telling = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let told = this.update(cx, |wb, cx| {
                    if let Some(calculating) = &mut wb.calculating {
                        calculating.told = true;
                    }
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
            }
        });
        self.calculating = Some(Calculating {
            run,
            revision,
            ended: None,
            told: false,
            _tasks: [work, telling],
        });
    }

    /// Says anew now and then how far the calculation of a file being
    /// opened is, until dropped.
    pub(super) fn tell_of_loading(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let calculates = |wb: &Self| wb.loading_run.as_ref()?.percent();
                let told = this.update(cx, |wb, cx| {
                    if calculates(wb).is_some() {
                        cx.notify();
                    }
                });
                if told.is_err() {
                    return;
                }
            }
        })
    }

    /// Puts in place what the calculation of the book as it `was` at
    /// `revision` found, all of it or as much as it came to.
    fn calculated(&mut self, revision: u64, was: Book, mut book: Book, cx: &mut Context<Self>) {
        // The task this is called from is dropped with it, and is at its
        // end. A change made since Esc has it go on.
        let ended = self.calculating.take().and_then(|c| c.ended);
        let ended = ended == Some(self.state.revision());
        self.state.take_results(revision, &was, &mut book);
        if ended {
            self.state.leave_calculation();
        }
        // Large books take a while to be let go.
        cx.background_executor()
            .spawn(async move { drop((was, book)) })
            .detach();
        self.sync_siblings(cx);
        self.settle_calculation(cx);
        cx.notify();
    }

    /// Esc: ends the calculation under way, that of a file being opened
    /// included. `false` when there is none.
    pub(super) fn end_calculation(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(run) = &self.loading_run {
            // Before it calculates, there is nothing to end.
            let calculates = run.percent().is_some();
            if calculates {
                run.stop();
            }
            return calculates;
        }
        if !self.is_calculating() {
            return false;
        }
        // The window that does it has what is done put in place.
        let others = self.others(cx).into_iter();
        let ending = others.fold(self.end_own_calculation(), |ending, other| {
            ending | (other.update(cx, |wb, _| wb.end_own_calculation())).unwrap_or(false)
        });
        if !ending {
            self.state.leave_calculation();
            self.sync_siblings(cx);
        }
        cx.notify();
        true
    }

    fn end_own_calculation(&mut self) -> bool {
        if let Some(calculating) = &mut self.calculating {
            calculating.ended = Some(self.state.revision());
            calculating.run.stop();
        }
        self.calculating.is_some()
    }

    /// The status bar's words on a calculation under way, as Excel's.
    pub(super) fn calculating_hint(&self) -> Option<SharedString> {
        let words = |run: &CalcRun| {
            let threads = match calc_threads() {
                1 => "1 thread".to_owned(),
                n => format!("{n} threads"),
            };
            let percent = run.percent().unwrap_or(0);
            format!("Calculating: ({threads}) {percent}%").into()
        };
        if let Some(run) = &self.loading_run {
            return run.percent().map(|_| words(run));
        }
        match &self.calculating {
            Some(c) => c.told.then(|| words(&c.run)),
            // Paused for an entry, or another window's.
            None => self.is_calculating().then(|| "Calculate".into()),
        }
    }

    /// Does `then`, a save, once no calculation is under way, and says
    /// whether it was done. The file has the values of all formulas then,
    /// or those there are when the calculation was ended.
    pub(super) fn when_calculated(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> Task<bool> + 'static,
    ) -> Task<bool> {
        self.save_waits = true;
        let opened = self.books_opened;
        self.notice = Some(Notice::info(
            "Saves when the calculation is done. Esc ends it.",
        ));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK / 4).await;
                let waits = this.update(cx, |wb, _| {
                    let gone = wb.books_opened != opened;
                    wb.save_waits &= !gone;
                    (gone, wb.is_calculating() || wb.loading.is_some())
                });
                match waits {
                    Ok((false, true)) => {}
                    Ok((false, false)) => break,
                    // Another file was opened in the window, or it closed.
                    Ok((true, _)) | Err(_) => return false,
                }
            }
            let done = this.update_in(cx, |wb, window, cx| {
                wb.save_waits = false;
                then(wb, window, cx)
            });
            match done {
                Ok(done) => done.await,
                Err(_) => false,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Action, Entity, TestAppContext, VisualTestContext, WindowHandle};

    use super::super::calc::CalculateNow;
    use super::super::sort::SortDialog;
    use super::super::windows::NewWindowOnBook;
    use super::super::{InsertRows, key_bindings, primary};
    use super::*;
    use crate::test_folder::Folder;

    /// How long one waits in tests before it starts, for what is done
    /// meanwhile.
    pub(super) const HELD: Duration = Duration::from_secs(1);

    /// A window on a new workbook in which every calculation lasts longer
    /// than a moment.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(key_bindings());
            super::all_last_long(cx);
        });
        cx.add_window_view(|window, cx| {
            let wb = Workbook::new(Book::new(), None, None, cx);
            window.focus(&wb.focus, cx);
            wb
        })
    }

    fn shown(wb: &Entity<Workbook>, vcx: &VisualTestContext, cell: &str) -> String {
        wb.read_with(vcx, |wb, _| {
            wb.state.display(cell.parse().unwrap()).unwrap_or_default()
        })
    }

    fn hint(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> Option<String> {
        wb.read_with(vcx, |wb, _| {
            let hint = wb.calculating_hint().or_else(|| wb.calculate_hint());
            hint.map(|h| h.to_string())
        })
    }

    fn calculates(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> bool {
        wb.read_with(vcx, |wb, _| wb.is_calculating())
    }

    fn pass(vcx: &mut VisualTestContext, time: Duration) {
        vcx.executor().advance_clock(time);
        vcx.run_until_parked();
    }

    /// `text` into the active cell, and Enter.
    fn enter(vcx: &mut VisualTestContext, text: &str) {
        vcx.simulate_input(text);
        vcx.simulate_keystrokes("enter");
    }

    #[gpui::test]
    fn a_long_calculation_goes_on_beside_the_window(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        assert!(calculates(&wb, vcx));
        // Not told of before it has lasted.
        assert_eq!(hint(&wb, vcx).as_deref(), Some("Calculate"));
        pass(vcx, TICK);
        let told = hint(&wb, vcx).unwrap();
        assert!(told.starts_with("Calculating: ("), "{told}");
        assert!(told.ends_with(" 0%"), "{told}");
        // The sheet is moved on meanwhile.
        vcx.simulate_keystrokes("up up");
        let active = wb.read_with(vcx, |wb, _| wb.state.active());
        assert_eq!(active.to_string(), "A1");
        pass(vcx, HELD * 3);
        assert!(!calculates(&wb, vcx));
        assert_eq!(shown(&wb, vcx, "A2"), "10");
        assert_eq!(hint(&wb, vcx), None);
    }

    #[gpui::test]
    fn escape_ends_it_until_f9_or_the_next_change(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        pass(vcx, HELD * 3);
        vcx.simulate_keystrokes("up up");
        enter(vcx, "6");
        assert!(calculates(&wb, vcx));
        vcx.simulate_keystrokes("escape");
        pass(vcx, HELD * 2);
        assert!(!calculates(&wb, vcx));
        assert_eq!(shown(&wb, vcx, "A2"), "10");
        assert_eq!(hint(&wb, vcx).as_deref(), Some("Calculate"));
        // Moving is no change.
        vcx.simulate_keystrokes("down");
        assert!(!calculates(&wb, vcx));
        vcx.simulate_keystrokes("f9");
        assert!(calculates(&wb, vcx));
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A2"), "12");
        assert_eq!(hint(&wb, vcx), None);

        vcx.simulate_keystrokes("ctrl-home");
        wb.update(vcx, |wb, cx| {
            wb.update_at_once(cx, |s| s.select(at("A1"), false));
        });
        enter(vcx, "7");
        vcx.simulate_keystrokes("escape");
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A2"), "12");
        wb.update(vcx, |wb, cx| {
            wb.update_at_once(cx, |s| s.select(at("C1"), false));
        });
        enter(vcx, "1");
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A2"), "14");
    }

    fn at(cell: &str) -> zcel_core::CellRef {
        cell.parse().unwrap()
    }

    #[gpui::test]
    fn entries_and_undo_during_it_are_kept(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        vcx.simulate_input("=A2+");
        assert!(wb.read_with(vcx, |wb, _| wb.calculating.is_some()));
        // It pauses for as long as the entry is open.
        pass(vcx, HELD * 3);
        assert!(wb.read_with(vcx, |wb, _| wb.calculating.is_none()));
        assert_eq!(shown(&wb, vcx, "A3"), "");
        vcx.simulate_input("1");
        vcx.simulate_keystrokes("enter");
        // Another entry before the first is worked out.
        enter(vcx, "=A3+1");
        vcx.simulate_keystrokes(primary("z"));
        pass(vcx, HELD * 3);
        assert!(!calculates(&wb, vcx));
        assert_eq!(shown(&wb, vcx, "A2"), "10");
        assert_eq!(shown(&wb, vcx, "A3"), "11");
        assert_eq!(shown(&wb, vcx, "A4"), "");
        for _ in 0..3 {
            vcx.simulate_keystrokes(primary("z"));
        }
        pass(vcx, HELD * 3);
        assert!(wb.read_with(vcx, |wb, _| wb.state.book.is_empty()));
    }

    #[gpui::test]
    fn commands_wait_for_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "=1+1");
        let revision = |vcx: &VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.revision());
        let before = revision(vcx);
        let commands: [Box<dyn Action>; 2] = [Box::new(SortDialog), Box::new(InsertRows)];
        for command in commands {
            vcx.update(|window, cx| window.dispatch_action(command, cx));
            vcx.run_until_parked();
        }
        wb.update(vcx, |wb, cx| {
            assert!(wb.calculation_holds());
            wb.update(cx, |s| s.insert_now(false));
        });
        assert!(!wb.read_with(vcx, |wb, _| wb.modal_dialog_open()));
        assert_eq!(revision(vcx), before);
        pass(vcx, HELD);
        vcx.dispatch_action(InsertRows);
        assert_ne!(revision(vcx), before);
    }

    /// Everything an entry is made with is there while the calculation
    /// pauses for it.
    #[gpui::test]
    fn an_entry_is_typed_as_ever_meanwhile(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        assert!(calculates(&wb, vcx));
        vcx.simulate_input("=A1+7");
        vcx.simulate_input("8");
        let text = |vcx: &VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let editor = wb.state.editor()?;
                Some(editor.buffer.text().to_owned())
            })
        };
        assert_eq!(text(vcx).as_deref(), Some("=A1+78"));
        vcx.simulate_keystrokes("backspace");
        assert_eq!(text(vcx).as_deref(), Some("=A1+7"));
        vcx.simulate_keystrokes(primary("z"));
        assert_eq!(text(vcx).as_deref(), Some(""));
        vcx.simulate_keystrokes(primary("y"));
        assert_eq!(text(vcx).as_deref(), Some("=A1+7"));
        vcx.simulate_keystrokes(&format!("f2 shift-left {}", primary("x")));
        assert_eq!(text(vcx).as_deref(), Some("=A1+"));
        vcx.simulate_keystrokes(primary("v"));
        assert_eq!(text(vcx).as_deref(), Some("=A1+7"));
        vcx.simulate_input("8");
        // The formula bar's Enter.
        press(&wb, vcx, "Enter");
        assert_eq!(text(vcx), None);
        pass(vcx, HELD * 3);
        assert_eq!(shown(&wb, vcx, "A3"), "83");
        // It stays on the cell. Its Cancel.
        enter(vcx, "=A1*3");
        assert!(calculates(&wb, vcx));
        vcx.simulate_input("9");
        press(&wb, vcx, "Cancel");
        assert_eq!(text(vcx), None);
        pass(vcx, HELD * 3);
        assert_eq!(shown(&wb, vcx, "A3"), "15");
        assert_eq!(shown(&wb, vcx, "A4"), "");
    }

    /// Presses the button drawn last called `name`.
    fn press(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, name: &str) {
        let presses = super::super::a11y_shell::seen::presses().into_iter();
        let (_, press) = presses.rev().find(|(n, _)| n.as_ref() == name).unwrap();
        wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
        vcx.run_until_parked();
    }

    /// An entry its rule has a question about, asked while others are
    /// worked out.
    #[gpui::test]
    fn the_answer_about_an_entry_is_taken_meanwhile(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        assert!(calculates(&wb, vcx));
        // One bracket too many: whether to take it out.
        enter(vcx, "=A1+7)");
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("Yes");
        vcx.run_until_parked();
        assert!(!vcx.has_pending_prompt());
        assert!(wb.read_with(vcx, |wb, _| wb.state.editor().is_none()));
        pass(vcx, HELD * 3);
        assert_eq!(shown(&wb, vcx, "A3"), "12");
    }

    #[gpui::test]
    fn one_of_an_earlier_state_does_not_go_on(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD * 2);
        enter(vcx, "=A1*2");
        let run = wb.read_with(vcx, |wb, _| wb.calculating.as_ref().unwrap().run.clone());
        assert!(!run.is_stopped());
        // No entry, for which it would pause.
        wb.update(vcx, |wb, cx| {
            wb.update_at_once(cx, |s| {
                s.select(at("A1"), false);
                s.delete();
            });
        });
        assert!(run.is_stopped());
        pass(vcx, HELD * 3);
        assert_eq!(shown(&wb, vcx, "A2"), "0");
    }

    #[gpui::test]
    fn a_change_just_after_escape_is_calculated(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        vcx.simulate_keystrokes("escape");
        // Before the calculation ended has put away its things.
        vcx.simulate_keystrokes("f9");
        pass(vcx, HELD * 3);
        assert_eq!(shown(&wb, vcx, "A2"), "10");
        assert_eq!(hint(&wb, vcx), None);
    }

    /// Commands that calculate where the window is drawn are changes too.
    #[gpui::test]
    fn what_escape_left_goes_on_with_any_command_that_calculates(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        vcx.simulate_keystrokes("escape");
        pass(vcx, HELD * 2);
        assert_eq!(hint(&wb, vcx).as_deref(), Some("Calculate"));
        // How a cell looks is none.
        vcx.dispatch_action(super::super::styling::ToggleBold);
        assert!(!calculates(&wb, vcx));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.define_name("Rate", None, "=3").unwrap());
        });
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A2"), "10");
        assert_eq!(hint(&wb, vcx), None);
    }

    /// A size dragged is the sheet's as it is dragged: without its step it
    /// could not be undone.
    #[gpui::test]
    fn a_column_is_not_dragged_meanwhile(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        let width = |vcx: &VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.col_width(0));
        let before = width(vcx);
        let drag = |vcx: &mut VisualTestContext, command: &str| {
            wb.update_in(vcx, |wb, window, cx| {
                let event = |x: f32| gpui::MouseDownEvent {
                    position: gpui::point(gpui::px(x), gpui::px(0.)),
                    click_count: 1,
                    ..Default::default()
                };
                wb.resize_mouse_down(super::super::Line::Column(0), &event(100.), window, cx);
                if command == "f9" {
                    wb.update_at_once(cx, |s| s.type_text("=1+1"));
                    wb.update_at_once(cx, |s| s.confirm(true));
                }
                let moved = gpui::MouseMoveEvent {
                    position: gpui::point(gpui::px(150.), gpui::px(0.)),
                    pressed_button: Some(gpui::MouseButton::Left),
                    ..Default::default()
                };
                wb.on_mouse_move(&moved, window, cx);
                wb.end_drag((false, false), cx);
            });
        };
        enter(vcx, "=A1*2");
        assert!(calculates(&wb, vcx));
        drag(vcx, "");
        assert_eq!(width(vcx), before);
        pass(vcx, HELD * 2);
        // One begun before the calculation is made whole.
        drag(vcx, "f9");
        assert!(calculates(&wb, vcx));
        assert_eq!(width(vcx), before + 50.);
        vcx.simulate_keystrokes(primary("z"));
        assert_eq!(width(vcx), before);
    }

    /// What opens a dialog or acts from a pane, however it is reached.
    #[gpui::test]
    fn dialogs_and_panes_wait_for_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD * 2);
        let sheet = wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| drop(s.add_watches("A1")));
            wb.state.sheet()
        });
        enter(vcx, "=A1*2");
        assert!(calculates(&wb, vcx));
        let act = |vcx: &mut VisualTestContext| {
            wb.update_in(vcx, |wb, window, cx| {
                wb.task_panes.watch = Some((sheet, at("A1")));
                wb.delete_watch(cx);
                wb.open_define_name(window, cx);
                (wb.state.watches().len(), wb.modal_dialog_open())
            })
        };
        assert_eq!(act(vcx), (1, false));
        pass(vcx, HELD * 2);
        assert_eq!(act(vcx), (0, true));
    }

    fn select(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) {
        wb.update(vcx, |wb, cx| {
            wb.update_at_once(cx, |s| s.select(at(cell), false));
        });
    }

    fn steps(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> u64 {
        wb.read_with(vcx, |wb, _| wb.state.steps_made())
    }

    /// F4 waits for a calculation, may start one, and is one step however
    /// that one ends. What was undone comes back at once.
    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn a_command_is_repeated_once_it_is_done(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        for input in ["5", "=A1*2", "7", "=A3*2", "9", "=A5*2"] {
            enter(vcx, input);
            pass(vcx, HELD * 2);
        }
        select(&wb, vcx, "A1");
        vcx.simulate_keystrokes("delete");
        assert!(calculates(&wb, vcx));
        let made = steps(&wb, vcx);
        select(&wb, vcx, "A3");
        vcx.simulate_keystrokes("f4 ctrl-y");
        assert_eq!(steps(&wb, vcx), made);
        assert_eq!(shown(&wb, vcx, "A3"), "7");
        pass(vcx, HELD * 2);
        vcx.simulate_keystrokes("f4");
        assert_eq!(steps(&wb, vcx), made + 1);
        assert_eq!(shown(&wb, vcx, "A3"), "");
        assert!(calculates(&wb, vcx));
        // Stopped, it is the command to repeat all the same.
        vcx.simulate_keystrokes("escape");
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A4"), "14");
        select(&wb, vcx, "A5");
        vcx.simulate_keystrokes("f4");
        assert_eq!(steps(&wb, vcx), made + 2);
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A4"), "0");
        assert_eq!(shown(&wb, vcx, "A6"), "0");
        // Each is undone by itself.
        vcx.simulate_keystrokes("ctrl-z");
        assert_eq!(shown(&wb, vcx, "A5"), "9");
        assert_eq!(shown(&wb, vcx, "A3"), "");
        assert!(calculates(&wb, vcx));
        vcx.simulate_keystrokes("ctrl-y");
        assert_eq!(shown(&wb, vcx, "A5"), "");
        vcx.simulate_keystrokes("ctrl-z ctrl-z");
        assert_eq!(shown(&wb, vcx, "A3"), "7");
        pass(vcx, HELD * 3);
        assert_eq!(shown(&wb, vcx, "A4"), "14");
        assert_eq!(shown(&wb, vcx, "A6"), "18");
    }

    /// Escape is for the edge held first.
    #[gpui::test]
    fn escape_lets_go_of_an_edge_before_it_ends_one(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD * 2);
        let width = |vcx: &VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.col_width(0));
        let before = width(vcx);
        wb.update_in(vcx, |wb, window, cx| {
            let press = gpui::MouseDownEvent {
                position: gpui::point(gpui::px(100.), gpui::px(0.)),
                click_count: 1,
                ..Default::default()
            };
            wb.resize_mouse_down(super::super::Line::Column(0), &press, window, cx);
            wb.update_at_once(cx, |s| {
                s.type_text("=A1*2");
                s.confirm(true);
            });
            let moved = gpui::MouseMoveEvent {
                position: gpui::point(gpui::px(150.), gpui::px(0.)),
                pressed_button: Some(gpui::MouseButton::Left),
                ..Default::default()
            };
            wb.on_mouse_move(&moved, window, cx);
        });
        assert_eq!(width(vcx), before + 50.);
        assert!(calculates(&wb, vcx));
        let made = steps(&wb, vcx);
        vcx.simulate_keystrokes("escape");
        assert_eq!(width(vcx), before);
        assert_eq!(steps(&wb, vcx), made);
        assert!(calculates(&wb, vcx));
        vcx.simulate_keystrokes("escape");
        pass(vcx, HELD * 2);
        assert!(!calculates(&wb, vcx));
        assert_eq!(hint(&wb, vcx).as_deref(), Some("Calculate"));
    }

    /// Going somewhere and selecting change nothing.
    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn one_looks_about_with_excels_keys_meanwhile(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD * 2);
        enter(vcx, "=A1*2");
        assert!(calculates(&wb, vcx));
        let revision = |vcx: &VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.revision());
        let before = revision(vcx);
        let active =
            |vcx: &VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.active().to_string());
        select(&wb, vcx, "A1");
        vcx.simulate_keystrokes("ctrl-]");
        assert_eq!(active(vcx), "A2");
        vcx.simulate_keystrokes("ctrl-[");
        assert_eq!(active(vcx), "A1");
        vcx.simulate_keystrokes("shift-down ctrl-.");
        assert_eq!(active(vcx), "A2");
        vcx.simulate_keystrokes("shift-backspace");
        assert!(wb.read_with(vcx, |wb, _| wb.state.selection().is_single()));
        vcx.simulate_keystrokes("f5");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.go_to_ui.dialog.is_some()));
        vcx.simulate_input("C7,D9");
        vcx.simulate_keystrokes("enter");
        assert_eq!(active(vcx), "C7");
        assert!(wb.read_with(vcx, |wb, _| wb.state.several_areas()));
        // These change cells, or open what does.
        vcx.simulate_keystrokes("ctrl-shift-3 ctrl--");
        assert!(wb.read_with(vcx, |wb, _| !wb.modal_dialog_open()));
        assert_eq!(revision(vcx), before);
        assert!(calculates(&wb, vcx));
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A2"), "10");
    }

    /// Go To takes an entry in progress, and what that starts goes on
    /// beside the window.
    #[gpui::test]
    fn go_to_takes_an_entry_first(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD * 2);
        vcx.simulate_input("=A1*2");
        vcx.dispatch_action(super::super::GoTo);
        assert!(wb.read_with(vcx, |wb, _| wb.go_to_ui.dialog.is_some()));
        assert!(calculates(&wb, vcx));
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A2"), "10");
    }

    /// Ctrl+' puts in a formula, which is there. A value that is still to
    /// be worked out is not put in as it was.
    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn the_cell_above_gives_no_earlier_value(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD * 2);
        enter(vcx, "=A1*2");
        pass(vcx, HELD * 2);
        select(&wb, vcx, "A1");
        enter(vcx, "6");
        assert!(calculates(&wb, vcx));
        let text = |vcx: &VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let editor = wb.state.editor()?;
                Some(editor.buffer.text().to_owned())
            })
        };
        select(&wb, vcx, "A3");
        vcx.simulate_keystrokes("ctrl-'");
        assert_eq!(text(vcx).as_deref(), Some("=A1*2"));
        vcx.simulate_keystrokes("escape");
        // In an entry, and where it would begin one.
        vcx.simulate_input("=1+");
        vcx.simulate_keystrokes("ctrl-shift-'");
        assert_eq!(text(vcx).as_deref(), Some("=1+"));
        let said = wb.read_with(vcx, |wb, _| wb.notice.as_ref().map(|n| n.text.clone()));
        assert_eq!(
            said.as_deref(),
            Some("The cell above is still being calculated.")
        );
        vcx.simulate_keystrokes("escape");
        assert!(calculates(&wb, vcx));
        vcx.simulate_keystrokes("ctrl-shift-'");
        assert_eq!(text(vcx), None);
        pass(vcx, HELD * 3);
        vcx.simulate_keystrokes("ctrl-shift-'");
        assert_eq!(text(vcx).as_deref(), Some("12"));
    }

    /// Ctrl+A right of a function's name is for its arguments, whose
    /// dialog waits: the formula is not selected, to be typed over.
    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn ctrl_a_after_a_function_leaves_the_formula(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD * 2);
        enter(vcx, "=A1*2");
        assert!(calculates(&wb, vcx));
        vcx.simulate_input("=SUM(");
        vcx.simulate_keystrokes("ctrl-a");
        vcx.simulate_input("A1");
        let text = wb.read_with(vcx, |wb, _| {
            wb.state.editor().unwrap().buffer.text().to_owned()
        });
        assert_eq!(text, "=SUM(A1");
    }

    /// Its list is of values, and what is hidden goes by them.
    #[gpui::test]
    fn the_list_of_a_filter_waits_for_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        for input in ["Date", "2024-01-05", "=A2+400"] {
            enter(vcx, input);
            pass(vcx, HELD * 2);
        }
        select(&wb, vcx, "A1");
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.toggle_filter().unwrap());
        });
        let change = |vcx: &mut VisualTestContext, date: &str| {
            wb.update(vcx, |wb, cx| {
                wb.update_at_once(cx, |s| s.set_cell(at("A2"), date).unwrap());
            });
            assert!(calculates(&wb, vcx));
        };
        let press = |vcx: &mut VisualTestContext| {
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_filter_menu_at_active(window, cx);
                wb.filter_menu.is_some()
            })
        };
        change(vcx, "2025-01-05");
        assert!(!press(vcx));
        pass(vcx, HELD * 2);
        assert!(press(vcx));
        // One that begins under the open list: Enter waits, and the list
        // stays with its ticks.
        vcx.run_until_parked();
        vcx.simulate_keystrokes("down down space");
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                let run = CalcRun::lasting(Duration::ZERO);
                run.watch(|| s.set_cell(at("A2"), "2025-01-06").unwrap());
            });
        });
        assert!(calculates(&wb, vcx));
        vcx.simulate_keystrokes("enter");
        let menu = |vcx: &VisualTestContext| wb.read_with(vcx, |wb, _| wb.filter_menu.is_some());
        assert!(menu(vcx));
        pass(vcx, HELD * 2);
        assert!(!calculates(&wb, vcx));
        vcx.simulate_keystrokes("enter");
        assert!(!menu(vcx));
        let hidden = wb.read_with(vcx, |wb, _| [1, 2].map(|r| wb.state.is_row_hidden(r)));
        assert_eq!(hidden, [false, true]);
    }

    /// Whole lines by Excel's keys are put in as by the command: at once,
    /// and what reads them after it.
    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn lines_go_in_by_keys_and_are_calculated_beside(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        for input in ["5", "=SUM(A1:A1)", "=ROW()"] {
            enter(vcx, input);
            pass(vcx, HELD * 2);
        }
        select(&wb, vcx, "A2");
        vcx.simulate_keystrokes("shift-space ctrl-shift-=");
        assert!(calculates(&wb, vcx));
        assert_eq!(shown(&wb, vcx, "A2"), "");
        // The next waits.
        vcx.simulate_keystrokes("ctrl-shift-=");
        assert_eq!(shown(&wb, vcx, "A3"), "5");
        pass(vcx, HELD * 2);
        assert_eq!(shown(&wb, vcx, "A4"), "4");
        assert_eq!(shown(&wb, vcx, "A5"), "");
    }

    /// A fill is calculated beside the window. The choices of its button are
    /// there when that is done, and then take the place of the fill.
    #[gpui::test]
    fn another_choice_waits_for_the_calculation(cx: &mut TestAppContext) {
        use super::super::cell_helpers::{ChooseInstead, FillTo};
        use crate::state::{Choice, FillChoice, FillHow};
        let (wb, vcx) = open(cx);
        for input in ["5", "=A1+1"] {
            enter(vcx, input);
            pass(vcx, HELD * 2);
        }
        select(&wb, vcx, "A2");
        let steps = wb.read_with(vcx, |wb, _| wb.state.undo_len());
        vcx.dispatch_action(FillTo {
            target: zcel_core::CellRange::new(at("A2"), at("A4")),
            choice: FillChoice::As(FillHow::COPY),
        });
        assert!(calculates(&wb, vcx));
        let formats = ChooseInstead {
            choice: Choice::Fill(FillChoice::As(FillHow::FORMATS)),
        };
        vcx.dispatch_action(formats.clone());
        let input = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                wb.state.input(at("A3")).map(|i| i.into_owned())
            })
        };
        assert_eq!(input(vcx).as_deref(), Some("=A2+1"));
        pass(vcx, HELD * 4);
        assert_eq!(shown(&wb, vcx, "A4"), "8");
        vcx.dispatch_action(formats);
        pass(vcx, HELD * 4);
        assert_eq!(input(vcx), None);
        let undo = wb.read_with(vcx, |wb, _| wb.state.undo_len());
        assert_eq!(undo, steps + 1);
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn ctrl_tab_goes_to_the_next_window_meanwhile(cx: &mut TestAppContext) {
        let (one, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD);
        let first = vcx.update(|window, _| window.window_handle());
        vcx.dispatch_action(NewWindowOnBook);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let active = |vcx: &mut VisualTestContext| vcx.update(|_, cx| cx.active_window());
        assert_eq!(active(vcx), Some(first));
        enter(vcx, "=A1*2");
        assert!(calculates(&one, vcx));
        vcx.simulate_keystrokes("ctrl-tab");
        vcx.run_until_parked();
        assert_ne!(active(vcx), Some(first));
        assert!(calculates(&one, vcx));
    }

    /// Whole lines, and cells one by one with Ctrl.
    #[gpui::test]
    fn cells_are_selected_with_the_mouse_meanwhile(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "=1+1");
        assert!(calculates(&wb, vcx));
        wb.update_in(vcx, |wb, window, cx| {
            let line = super::super::Line::Column(2);
            let press = |control: bool| gpui::MouseDownEvent {
                click_count: 1,
                modifiers: gpui::Modifiers {
                    control,
                    ..Default::default()
                },
                ..Default::default()
            };
            wb.header_mouse_down(line, &press(false), window, cx);
            assert_eq!(wb.state.selection().start.to_string(), "C1");
            assert!(wb.state.selection().rows() > 1000);
            wb.cell_mouse_down(at("B2"), &press(false), window, cx);
            wb.cell_mouse_down(at("D4"), &press(true), window, cx);
            assert!(wb.state.several_areas());
            wb.end_drag((false, false), cx);
        });
        assert!(calculates(&wb, vcx));
    }

    #[gpui::test]
    fn a_text_file_saved_with_earlier_values_says_so(cx: &mut TestAppContext) {
        let dir = Folder::new("save-stopped");
        let path = dir.join("Book.csv");
        let (wb, vcx) = open(cx);
        enter(vcx, "5");
        enter(vcx, "=A1*2");
        pass(vcx, HELD * 2);
        vcx.simulate_keystrokes("up up");
        enter(vcx, "6");
        vcx.simulate_keystrokes("escape");
        pass(vcx, HELD * 2);
        wb.update_in(vcx, |wb, window, cx| {
            wb.save_to(path.clone(), window, cx).detach();
        });
        vcx.run_until_parked();
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(written.lines().collect::<Vec<_>>(), ["6", "10"]);
        let said = wb.read_with(vcx, |wb, _| {
            wb.notice.as_ref().map(|n| n.text.clone()).unwrap()
        });
        assert!(said.contains("not calculated"), "{said}");
    }

    #[gpui::test]
    fn a_save_waits_for_all_values(cx: &mut TestAppContext) {
        let dir = Folder::new("save-calculating");
        let path = dir.join("Book.csv");
        let (wb, vcx) = open(cx);
        enter(vcx, "=1+1");
        wb.update_in(vcx, |wb, window, cx| {
            wb.save_to(path.clone(), window, cx).detach();
        });
        vcx.run_until_parked();
        assert!(!path.exists());
        pass(vcx, HELD);
        pass(vcx, TICK);
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "2");
        assert!(!wb.read_with(vcx, |wb, _| wb.save_waits || wb.is_dirty()));
    }

    #[gpui::test]
    fn a_window_closed_ends_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        enter(vcx, "=1+1");
        let run = wb.read_with(vcx, |wb, _| wb.calculating.as_ref().unwrap().run.clone());
        assert!(!run.is_stopped());
        drop(wb);
        vcx.update(|window, _| window.remove_window());
        vcx.run_until_parked();
        assert!(run.is_stopped());
    }

    #[gpui::test]
    fn windows_on_a_workbook_have_one_between_them(cx: &mut TestAppContext) {
        let (one, vcx) = open(cx);
        enter(vcx, "5");
        pass(vcx, HELD);
        vcx.dispatch_action(NewWindowOnBook);
        let mut all = (vcx.windows().into_iter()).filter_map(|w| w.downcast::<Workbook>());
        let other: WindowHandle<Workbook> =
            all.find(|w| w.entity(vcx).is_ok_and(|e| e != one)).unwrap();
        let two = other.entity(vcx).unwrap();
        let change = |vcx: &mut VisualTestContext, cell: &str, text: &str| {
            let (cell, text) = (at(cell), text.to_owned());
            two.update(vcx, |wb, cx| {
                wb.update_at_once(cx, |s| {
                    s.select(cell, false);
                    s.type_text(&text);
                    s.confirm(true);
                });
            });
            vcx.run_until_parked();
        };
        change(vcx, "A2", "=A1*2");
        assert!(calculates(&one, vcx) && calculates(&two, vcx));
        assert!(one.read_with(vcx, |wb, _| wb.calculating.is_some()));
        assert!(two.read_with(vcx, |wb, _| wb.calculating.is_none()));
        pass(vcx, HELD * 3);
        assert_eq!(shown(&one, vcx, "A2"), "10");
        assert_eq!(shown(&two, vcx, "A2"), "10");
        // Ended from the window that does not do it.
        change(vcx, "A1", "6");
        assert!(calculates(&one, vcx));
        two.update(vcx, |wb, cx| assert!(wb.end_calculation(cx)));
        pass(vcx, HELD * 2);
        assert!(!calculates(&one, vcx) && !calculates(&two, vcx));
        assert_eq!(shown(&one, vcx, "A2"), "10");
        // The other goes on with it when the first is closed.
        change(vcx, "A3", "=A1+1");
        one.update_in(vcx, |wb, window, cx| wb.close_window(window, cx));
        vcx.run_until_parked();
        pass(vcx, HELD * 3);
        assert!(!calculates(&two, vcx));
        assert_eq!(shown(&two, vcx, "A2"), "12");
        assert_eq!(shown(&two, vcx, "A3"), "7");
    }

    /// With the moment there is in use, no quick one is seen.
    #[gpui::test]
    fn a_short_one_is_done_at_once(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.update(|_, cx| cx.set_global(TestMoment(Duration::from_secs(1000))));
        enter(vcx, "=1+1");
        assert!(!calculates(&wb, vcx));
        assert_eq!(shown(&wb, vcx, "A1"), "2");
        vcx.dispatch_action(CalculateNow);
        assert!(!calculates(&wb, vcx));
        assert_eq!(hint(&wb, vcx), None);
    }
}
