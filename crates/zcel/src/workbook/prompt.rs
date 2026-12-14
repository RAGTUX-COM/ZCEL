//! zcel's own question box, in place of the system's: the save prompt on
//! closing, the alert for invalid data, and the other questions
//! `Window::prompt` asks.
//!
//! On Windows GPUI asks these in a task dialog whose buttons UI Automation
//! reports as panes with nothing to invoke, and which opens a moment
//! after it is asked for, so keys typed meanwhile reach the workbook. Here
//! the question is drawn in the window, takes the keyboard at once, and
//! its buttons are buttons to a screen reader. macOS keeps its own alert,
//! which VoiceOver reads well.
//!
//! The keys are a dialog's (`dialog_keys.rs`): Tab, Shift+Tab and the
//! arrows move between the buttons, Space and Enter press the one with
//! the focus, and Escape answers Cancel where there is one.

use gpui::accesskit::{Action as A11yAction, Role};
use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, PromptButton, PromptHandle, PromptLevel, PromptResponse,
    RenderablePromptHandle, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::a11y_shell::Access;
use super::colors;
use super::dialog::focus_ring;
use super::dialog_keys::{self, Kind};
use super::keyboard::Part;
use crate::workbook::tokens::{self, TokenStyle};

/// How wide the box is, in pixels.
const WIDTH: f32 = 380.;

/// Has zcel draw the questions it asks, where the system's box is not
/// one a screen reader can work.
pub fn install(cx: &mut App) {
    if cfg!(target_os = "macos") {
        return;
    }
    draw_prompts(cx);
}

/// Has zcel draw the questions it asks.
fn draw_prompts(cx: &mut App) {
    cx.set_prompt_builder(build);
}

fn build(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    buttons: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| Question {
        level,
        message: message.to_owned().into(),
        detail: detail.map(|d| d.to_owned().into()),
        buttons: buttons.to_vec(),
        at: 0,
        focus: cx.focus_handle(),
    });
    handle.with_view(view, window, cx)
}

/// A question the window is asking, with a button for each answer.
struct Question {
    level: PromptLevel,
    message: SharedString,
    detail: Option<SharedString>,
    buttons: Vec<PromptButton>,
    /// The button with the focus: the first as the box opens, which is
    /// the one Enter presses.
    at: usize,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for Question {}

impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a key does in a question of `count` buttons with the focus on
/// the one at `at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Focus(usize),
    Answer(usize),
    Nothing,
}

/// The step `key` takes; `cancel` is the place of the Cancel button.
fn step(count: usize, at: usize, cancel: Option<usize>, key: &str, shift: bool) -> Step {
    let kinds = vec![Kind::Button; count];
    let moved =
        |forward| dialog_keys::tab(&kinds, Some(at), forward).map_or(Step::Nothing, Step::Focus);
    match key {
        "tab" => moved(!shift),
        "right" | "down" => moved(true),
        "left" | "up" => moved(false),
        "enter" | "space" if at < count => Step::Answer(at),
        "escape" => cancel.map_or(Step::Nothing, Step::Answer),
        _ => Step::Nothing,
    }
}

impl Question {
    fn cancel(&self) -> Option<usize> {
        self.buttons.iter().position(PromptButton::is_cancel)
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Whatever the key, it is the question's: nothing under it hears.
        cx.stop_propagation();
        let keys = &event.keystroke;
        let mods = keys.modifiers;
        if mods.control || mods.alt || mods.platform {
            return;
        }
        match step(
            self.buttons.len(),
            self.at,
            self.cancel(),
            keys.key.as_str(),
            mods.shift,
        ) {
            Step::Focus(at) => {
                self.at = at;
                cx.notify();
            }
            Step::Answer(at) => cx.emit(PromptResponse(at)),
            Step::Nothing => {}
        }
    }

    fn button(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = self.buttons[index].label().clone();
        let focused = self.at == index;
        let el = Access::new(Role::Button, label.clone())
            .current(focused)
            .apply(div().id(("answer", index)));
        let press = cx.listener(move |_, _: &(), _, cx| cx.emit(PromptResponse(index)));
        let focus = cx.listener(move |this, _: &(), _, cx| {
            this.at = index;
            cx.notify();
        });
        focus_ring(el, focused)
            .h(px(tokens::CONTROL_H))
            .px_3()
            .flex()
            .items_center()
            .radius_medium()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke_control())
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .active(|d| d.bg(colors::bg1_pressed()))
            .child(label)
            .on_a11y_action(A11yAction::Click, move |_, window, cx: &mut App| {
                press(&(), window, cx)
            })
            .on_a11y_action(A11yAction::Focus, move |_, window, cx: &mut App| {
                focus(&(), window, cx)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PromptResponse(index));
                }),
            )
    }
}

impl Render for Question {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let left = ((f32::from(viewport.width) - WIDTH) / 2.).max(0.);
        let top = (f32::from(viewport.height) / 4.).max(0.);
        let mut access = Access::new(
            match self.level {
                PromptLevel::Info => Role::Dialog,
                PromptLevel::Warning | PromptLevel::Critical => Role::AlertDialog,
            },
            self.message.clone(),
        )
        .modal();
        if let Some(detail) = &self.detail {
            access = access.description(detail.clone());
        }
        // The box before its buttons, as a screen reader meets them.
        let panel = access.apply(div().id("question"));
        // Drawn after the window's own parts, it holds the keyboard over
        // them while it asks (`keyboard.rs`).
        let buttons: Vec<Stateful<Div>> = super::keyboard::drawing(Part::Question, || {
            (0..self.buttons.len())
                .map(|i| self.button(i, cx))
                .collect()
        });
        let panel = panel
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(WIDTH))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .radius_xlarge()
            .elevation(tokens::SHADOW64)
            .occlude()
            .child(div().type_body_strong().child(self.message.clone()))
            .children(self.detail.clone().map(|detail| div().child(detail)))
            .child(div().mt_1().flex().justify_end().gap_2().children(buttons));
        // A layer over the whole window, so the pointer reaches nothing
        // under the question.
        div()
            .size_full()
            .font_family(tokens::interface_font(cx))
            .type_body()
            .text_color(colors::fg1())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                    ),
            )
            .child(super::motion::enter(
                panel,
                "motion: question",
                super::motion::DIALOG,
            ))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::{Workbook, key_bindings};

    #[test]
    fn the_keys_move_between_the_answers_and_press_one() {
        // Save, Don't Save, Cancel: Tab and the arrows go round, Shift+Tab
        // and Left go back, Space and Enter answer, Escape is Cancel.
        assert_eq!(step(3, 0, Some(2), "tab", false), Step::Focus(1));
        assert_eq!(step(3, 2, Some(2), "tab", false), Step::Focus(0));
        assert_eq!(step(3, 0, Some(2), "tab", true), Step::Focus(2));
        assert_eq!(step(3, 1, Some(2), "right", false), Step::Focus(2));
        assert_eq!(step(3, 1, Some(2), "left", false), Step::Focus(0));
        assert_eq!(step(3, 1, Some(2), "enter", false), Step::Answer(1));
        assert_eq!(step(3, 1, Some(2), "space", false), Step::Answer(1));
        assert_eq!(step(3, 0, Some(2), "escape", false), Step::Answer(2));
        // With no Cancel to answer, Escape leaves the question open.
        assert_eq!(step(2, 0, None, "escape", false), Step::Nothing);
        assert_eq!(step(2, 0, None, "x", false), Step::Nothing);
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(key_bindings());
            draw_prompts(cx);
        });
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn a_question_takes_the_keyboard_until_it_is_answered(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let text = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                wb.state.display(CellRef::new(0, 0)).unwrap_or_default()
            })
        };
        let mut answer = vcx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                "Do you want to save the changes?",
                Some("Your changes will be lost if you don't save them."),
                &["Save", "Don't Save", "Cancel"],
                cx,
            )
        });
        vcx.run_until_parked();
        // It reads as a modal alert with three buttons, the first focused.
        let frame = seen::last_frame();
        let alert = frame
            .iter()
            .find(|a| a.role == Role::AlertDialog)
            .expect("the question is in the tree");
        assert!(alert.modal);
        assert_eq!(alert.label.as_ref(), "Do you want to save the changes?");
        let buttons: Vec<(String, bool)> = frame
            .iter()
            .skip_while(|a| a.role != Role::AlertDialog)
            .filter(|a| a.role == Role::Button)
            .map(|a| (a.label.to_string(), a.current))
            .collect();
        assert_eq!(
            buttons,
            [
                ("Save".to_owned(), true),
                ("Don't Save".to_owned(), false),
                ("Cancel".to_owned(), false)
            ]
        );
        // Typing does not reach the workbook under it.
        vcx.simulate_input("zz");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(text(&wb, vcx), "");
        // That Enter pressed Save, the button with the focus.
        assert_eq!(answer.try_recv().ok().flatten(), Some(0));
        // The workbook has the keyboard again.
        vcx.simulate_input("7");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(text(&wb, vcx), "7");
    }

    #[gpui::test]
    fn the_menus_wait_while_a_question_is_asked(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // A menu open as the question comes is closed, and does not take
        // the keyboard back from it.
        wb.update_in(vcx, |wb, _, cx| {
            let items = vec![gpui::MenuItem::action("Cancel", crate::workbook::Cancel)];
            wb.open_menu(items, gpui::point(gpui::px(40.), gpui::px(40.)), cx);
        });
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.menu_open()));
        let mut answer = vcx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                "Do you want to save the changes?",
                None,
                &["Save", "Don't Save", "Cancel"],
                cx,
            )
        });
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
        // Alt and a letter do not open a menu under the question.
        vcx.simulate_keystrokes("alt-f");
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
        // The keys are still the question's: Tab, then Enter answers
        // Don't Save.
        vcx.simulate_keystrokes("tab enter");
        vcx.run_until_parked();
        assert_eq!(answer.try_recv().ok().flatten(), Some(1));
    }

    #[gpui::test]
    fn a_file_changed_on_disk_waits_for_the_question_on_screen(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let path =
            std::env::temp_dir().join(format!("zcel-prompt-watch-{}.xlsx", std::process::id()));
        std::fs::write(&path, b"changed by another program").unwrap();
        // The window's file, which has changed since it was read.
        wb.update_in(vcx, |wb, window, cx| {
            wb.path = Some(path.clone());
            wb.file_modified = None;
            wb.watch_file(window, cx);
        });
        let mut answer = vcx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                "Do you want to save the changes?",
                None,
                &["Save", "Don't Save", "Cancel"],
                cx,
            )
        });
        vcx.run_until_parked();
        // The watcher looks, and does not put its question in place of
        // the one being answered, which would answer that one for nobody.
        vcx.executor()
            .advance_clock(std::time::Duration::from_secs(5));
        vcx.run_until_parked();
        assert_eq!(answer.try_recv(), Ok(None));
        assert!(!wb.read_with(vcx, |wb, _| wb.reload_prompt_open));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert_eq!(answer.try_recv().ok().flatten(), Some(2));
        // Once it is answered, the reload is offered.
        vcx.executor()
            .advance_clock(std::time::Duration::from_secs(5));
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.reload_prompt_open));
        std::fs::remove_file(&path).ok();
    }

    #[gpui::test]
    fn tab_then_space_answers_the_next_button_and_escape_cancels(cx: &mut TestAppContext) {
        let (_wb, vcx) = open(cx);
        let ask = |vcx: &mut VisualTestContext| {
            let answer = vcx.update(|window, cx| {
                window.prompt(
                    PromptLevel::Info,
                    "Reload?",
                    None,
                    &["Reload", "Keep This Version", "Cancel"],
                    cx,
                )
            });
            vcx.run_until_parked();
            answer
        };
        let mut answer = ask(vcx);
        vcx.simulate_keystrokes("tab space");
        vcx.run_until_parked();
        assert_eq!(answer.try_recv().ok().flatten(), Some(1));
        let mut answer = ask(vcx);
        vcx.simulate_keystrokes("shift-tab");
        vcx.run_until_parked();
        let focused: Vec<String> = seen::last_frame()
            .into_iter()
            .filter(|a| a.current && a.role == Role::Button)
            .map(|a| a.label.to_string())
            .collect();
        assert_eq!(focused, ["Cancel"]);
        vcx.simulate_keystrokes("left escape");
        vcx.run_until_parked();
        assert_eq!(answer.try_recv().ok().flatten(), Some(2));
    }
}
