//! What a dialog has asked for, worked out on another thread while the
//! dialog waits: a tool of Data Analysis, a forecast sheet. The window
//! goes on answering, a small dialog says how far the work is once it
//! takes a moment, and Stop goes back to the dialog that asked. Excel
//! holds its window until such work ends, and has no Stop.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use gpui::{Context, SharedString, Stateful, Window, div, prelude::*};

use super::forms::Form;
use super::{Cancel, Confirm, Workbook, dialog};

const WIDTH: f32 = 320.;
/// How long the dialog that asked is left as it is, and then how often it
/// is said how far the work is.
const SHOWN_EVERY: Duration = Duration::from_millis(250);

/// Work under way, in the place of the dialog that asked for it.
pub(super) struct Working {
    title: SharedString,
    run: Run,
    /// It has taken a moment, and is shown in the dialog's place.
    shown: bool,
    /// The dialog that asked, to go back to. It is there until the work
    /// ends.
    asked: Option<Box<Form>>,
}

/// What the window and the thread share.
#[derive(Clone, Default)]
struct Run {
    stop: Arc<AtomicBool>,
    /// The hundredths done.
    done: Arc<AtomicU32>,
}

impl Drop for Working {
    /// Stopped, done, or gone with its window: the thread ends too.
    fn drop(&mut self) {
        self.run.stop.store(true, Ordering::Relaxed);
    }
}

impl Working {
    /// The dialog to draw: the one that asked, for work that is soon done.
    pub(super) fn in_front(&self) -> Option<&Form> {
        self.asked.as_deref().filter(|_| !self.shown)
    }
}

impl Workbook {
    /// Works `job` out on another thread, `asked` being the dialog that
    /// asked for it, and hands what it gives to `done` along with that
    /// dialog. The job is given a function to call every so often with the
    /// share of the work that is done, which says whether to go on. After
    /// Stop nothing is handed over, whether the job looked or not.
    pub(super) fn work<T: Send + 'static>(
        &mut self,
        title: impl Into<SharedString>,
        asked: Form,
        job: impl FnOnce(&mut dyn FnMut(f64) -> bool) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, Form, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let run = Run::default();
        let working = Working {
            title: title.into(),
            run: run.clone(),
            shown: false,
            asked: Some(Box::new(asked)),
        };
        self.replace_form(Form::Working(working), window, cx);
        let theirs = run.clone();
        let made = cx.background_executor().spawn(async move {
            job(&mut |share| {
                let hundredths = (share * 100.) as u32;
                theirs.done.store(hundredths, Ordering::Relaxed);
                !theirs.stop.load(Ordering::Relaxed)
            })
        });
        let timer = cx.background_executor().clone();
        let shown = run.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                timer.timer(SHOWN_EVERY).await;
                let going = this.update(cx, |this, cx| match this.working(&shown) {
                    Some(working) => {
                        working.shown = true;
                        cx.notify();
                        true
                    }
                    None => false,
                });
                if !going.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Stopped, or the dialog went.
                if this.working(&run).is_none() {
                    return;
                }
                if let Some(asked) = this.end_work() {
                    done(this, made, asked, window, cx);
                }
            });
        })
        .detach();
    }

    /// The work under way, if it is that of `run`.
    fn working(&mut self, run: &Run) -> Option<&mut Working> {
        match &mut self.forms.dialog {
            Some(Form::Working(w)) if Arc::ptr_eq(&w.run.stop, &run.stop) => Some(w),
            _ => None,
        }
    }

    /// Takes the work away, and gives the dialog that asked for it, to be
    /// opened again or closed.
    fn end_work(&mut self) -> Option<Form> {
        let Some(Form::Working(working)) = &mut self.forms.dialog else {
            return None;
        };
        let asked = working.asked.take();
        self.forms.dialog = None;
        asked.map(|form| *form)
    }

    fn stop_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(asked) = self.end_work() {
            self.replace_form(asked, window, cx);
        }
    }

    pub(super) fn working_panel(
        &self,
        working: &Working,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let said = match working.run.done.load(Ordering::Relaxed) {
            0 => "Working\u{2026}".to_owned(),
            done => format!("Working\u{2026} {done}%"),
        };
        self.form_panel(working.title.clone(), WIDTH, window, cx)
            .child(div().child(SharedString::from(said)))
            .child(dialog::buttons([dialog::default_button(
                "&Stop",
                cx,
                Self::stop_work,
            )]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.stop_work(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.stop_work(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;
    use crate::workbook::toolpak::ToolForm;

    fn dialogs() -> Vec<String> {
        let nodes = seen::last_frame();
        let dialogs = nodes.iter().filter(|n| n.role == Role::Dialog);
        dialogs.map(|n| n.label.to_string()).collect()
    }

    fn draw(vcx: &mut VisualTestContext) {
        vcx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// A dialog that has asked for work its thread has not come to yet.
    fn asked(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            let asked = Form::Tool(Box::new(ToolForm::new(
                crate::workbook::toolpak::Kind::Random,
                None,
            )));
            wb.work(
                "Random Number Generation",
                asked,
                |watch| watch(0.5),
                |this, went_on, _, _, cx| {
                    assert!(went_on);
                    this.update(cx, |s| s.type_text("made"));
                },
                window,
                cx,
            );
        });
        (wb, vcx)
    }

    #[gpui::test]
    fn work_is_shown_once_it_takes_a_moment_and_can_be_stopped(cx: &mut TestAppContext) {
        let (wb, vcx) = asked(cx);
        draw(vcx);
        // The dialog that asked is still there.
        assert_eq!(dialogs(), ["Random Number Generation"]);
        let stop = || {
            let nodes = seen::last_frame();
            nodes
                .iter()
                .any(|n| n.role == Role::Button && n.label == "Stop")
        };
        assert!(!stop());
        wb.update(vcx, |wb, _| {
            let Some(Form::Working(working)) = &mut wb.forms.dialog else {
                panic!("not at work");
            };
            working.shown = true;
        });
        draw(vcx);
        assert_eq!(dialogs(), ["Random Number Generation"]);
        assert!(stop());
        wb.update_in(vcx, |wb, window, cx| wb.stop_work(window, cx));
        vcx.run_until_parked();
        // Back in the dialog, and nothing was done with what was made.
        wb.read_with(vcx, |wb, _| {
            assert!(matches!(wb.forms.dialog, Some(Form::Tool(_))));
            assert!(!wb.state.can_undo());
        });
    }

    #[gpui::test]
    fn work_that_ends_hands_over_what_it_made(cx: &mut TestAppContext) {
        let (wb, vcx) = asked(cx);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert!(wb.forms.dialog.is_none()));
    }
}
