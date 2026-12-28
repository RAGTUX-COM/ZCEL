//! Insert > Screenshot: a picture of another window, chosen by its
//! title, and Screen Clipping, a part of the screen. What the system is
//! asked for is in `screen.rs`, and only once a command here is chosen:
//! the ribbon's list names no window and shows no picture of one, where
//! Excel's shows them as soon as it opens.

use std::cell::Cell;
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AsyncWindowContext, Bounds, Context, CursorStyle, Div, MenuItem, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, RenderImage, Stateful, WeakEntity, Window, actions, canvas, div,
    prelude::*, px,
};
use zcel_core::Picture;

use super::a11y_shell::Access;
use super::dialog_field::column;
use super::document::Notice;
use super::forms::Form;
use super::screen::{Failure, OpenWindow, Part, Pick, Screen, Shot, Windows};
use super::{Cancel, Confirm, Workbook, controls, dialog, widgets};
use crate::ribbon::facts::Facts;
use crate::workbook::colors;

actions!(zcel, [ScreenshotWindow, ScreenClipping]);

const PICK_W: f32 = 420.;
const PICK_LIST_H: f32 = 186.;
/// The largest the screen is shown to mark a part of it, and what the
/// dialog has around it.
const SHOWN: (f32, f32) = (960., 560.);
const AROUND: (f32, f32) = (26., 200.);
/// How long zcel's window takes to leave the screen.
const LEAVES: Duration = Duration::from_millis(400);
/// How often a picture taken looks whether the person is done with the
/// entry or the dialog they went on to.
const WAITS: Duration = Duration::from_millis(200);
const ELSEWHERE: &str = "The screenshot was not inserted: another workbook was opened in this \
     window meanwhile.";
/// A drag shorter than this, in pixels as shown, marks nothing.
const LEAST: f32 = 3.;

/// The list of the ribbon's button.
pub fn screenshot_menu(_: &Facts) -> Vec<MenuItem> {
    vec![
        MenuItem::action("Available Windows\u{2026}", ScreenshotWindow),
        MenuItem::action("Screen Clipping", ScreenClipping),
    ]
}

/// The windows there are to take a picture of.
pub(super) struct WindowsDialog {
    from: Arc<dyn Windows>,
    windows: Vec<OpenWindow>,
    picked: usize,
}

/// The screen as it was, to mark a part of.
pub(super) struct ClippingDialog {
    shot: Arc<Shot>,
    image: Arc<RenderImage>,
    /// How large it is shown.
    size: (f32, f32),
    /// Where the drag began and where it is, as parts of its width and
    /// height.
    marked: Option<[(f32, f32); 2]>,
}

/// How large a shot is shown where `room` is.
fn shown_size(shot: (u32, u32), room: (f32, f32)) -> (f32, f32) {
    let (w, h) = (shot.0.max(1) as f32, shot.1.max(1) as f32);
    let scale = (room.0 / w).min(room.1 / h).min(1.);
    ((w * scale).max(1.), (h * scale).max(1.))
}

impl ClippingDialog {
    fn new(shot: Shot, room: (f32, f32), scale: f32) -> Self {
        let size = shown_size((shot.width, shot.height), room);
        let dots = |v: f32| (v * scale).ceil() as u32;
        let small = shot.shrunk(dots(size.0), dots(size.1));
        Self {
            shot: Arc::new(shot),
            image: Arc::new(RenderImage::new(vec![small.into_frame()])),
            size,
            marked: None,
        }
    }

    /// What is marked, as parts of the width and height: left, top, right
    /// and bottom.
    fn frame(&self) -> Option<[f32; 4]> {
        let [(x, y), (to_x, to_y)] = self.marked?;
        let frame = [x.min(to_x), y.min(to_y), x.max(to_x), y.max(to_y)];
        let wide = (frame[2] - frame[0]) * self.size.0;
        let high = (frame[3] - frame[1]) * self.size.1;
        (wide >= LEAST && high >= LEAST).then_some(frame)
    }

    /// The marked part in the shot's pixels, or all of it.
    fn part(&self) -> Part {
        let (w, h) = (self.shot.width, self.shot.height);
        let Some([left, top, right, bottom]) = self.frame() else {
            return [0, 0, w, h];
        };
        let at = |part: f32, of: u32| (part * of as f32).round() as u32;
        [at(left, w), at(top, h), at(right, w), at(bottom, h)]
    }
}

/// How far across and down `at` a point is, no further than its edges.
fn along(at: Bounds<Pixels>, point: Point<Pixels>) -> (f32, f32) {
    let part = |from: Pixels, size: Pixels, v: Pixels| {
        (f32::from(v - from) / f32::from(size).max(1.)).clamp(0., 1.)
    };
    (
        part(at.origin.x, at.size.width, point.x),
        part(at.origin.y, at.size.height, point.y),
    )
}

/// The window's number to the system. A test's has none.
fn own_id(window: &Window) -> Option<isize> {
    #[cfg(windows)]
    return super::arrange::native(window).map(super::window_place::Native::id);
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Brings the window back that made way for the screen. Not while the
/// application is being updated (`window_place.rs`).
fn come_back(cx: &mut AsyncWindowContext) {
    #[cfg(windows)]
    if let Ok(Some(window)) = cx.update(|window, _| super::arrange::native(window))
        && window.activate()
    {
        return;
    }
    let _ = cx.update(|window, _| {
        if !cfg!(test) {
            window.activate_window();
        }
    });
}

impl Workbook {
    pub(super) fn screenshot_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ScreenshotWindow, window, cx| {
            this.take_screenshot(Pick::Window, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ScreenClipping, window, cx| {
            this.take_screenshot(Pick::Clipping, window, cx);
        }))
    }

    /// Asks the system, unless the sheet takes no picture: then nothing
    /// is captured.
    fn take_screenshot(&mut self, what: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let mut may = !self.is_modal();
        if may {
            self.update(cx, |s| may = s.may_insert_object());
        }
        if !may {
            return;
        }
        match (Screen::of(cx), what) {
            (None, _) => self.say(Notice::info("zcel can't take screenshots here."), cx),
            (Some(Screen::Picks(picker)), _) => {
                self.insert_when_taken(picker.pick(what), window, cx);
            }
            (Some(Screen::Lists(windows)), Pick::Window) => {
                let own = own_id(window);
                cx.spawn_in(window, async move |this, cx| {
                    let from = windows.clone();
                    let found = cx.background_spawn(async move { windows.list(own) }).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.ask_which_window(from, found, window, cx);
                    });
                })
                .detach();
            }
            (Some(Screen::Lists(windows)), Pick::Clipping) => {
                if !cfg!(test) {
                    window.minimize_window();
                }
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(LEAVES).await;
                    let taken = cx.background_spawn(async move { windows.screen() }).await;
                    come_back(cx);
                    Self::ask_which_part(&this, taken, cx);
                })
                .detach();
            }
        }
    }

    fn say(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.notice = Some(notice);
        cx.notify();
    }

    fn say_failure(&mut self, failure: &Failure, cx: &mut Context<Self>) {
        if let Some(said) = failure.said() {
            self.say(Notice::error(said), cx);
        }
    }

    /// Puts what is being taken on the sheet. That can be a while, and the
    /// person may have gone on to an entry or a dialog, which a picture
    /// put in at once would end, or be lost to: it waits until that is
    /// done. In another workbook opened here meanwhile it has no place.
    fn insert_when_taken(
        &mut self,
        taken: impl Future<Output = Result<Picture, Failure>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let book = self.books_opened;
        cx.spawn_in(window, async move |this, cx| {
            let mut taken = Some(cx.background_spawn(taken).await);
            loop {
                let waits = this.update(cx, |this, cx| {
                    if this.is_modal() || this.state.editor().is_some() {
                        return true;
                    }
                    match taken.take() {
                        Some(Ok(_)) if this.books_opened != book => {
                            this.say(Notice::warning(ELSEWHERE), cx);
                        }
                        Some(Ok(picture)) => this.update(cx, |s| {
                            s.insert_picture(picture, None);
                        }),
                        Some(Err(failure)) => this.say_failure(&failure, cx),
                        None => {}
                    }
                    false
                });
                // An error is that of a window closed meanwhile.
                if !waits.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(WAITS).await;
            }
        })
        .detach();
    }

    fn ask_which_window(
        &mut self,
        from: Arc<dyn Windows>,
        windows: Vec<OpenWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if windows.is_empty() {
            let none = "There is no other window to capture. One that is minimized can't be.";
            self.say(Notice::info(none), cx);
            return;
        }
        let form = Form::ScreenWindows(WindowsDialog {
            from,
            windows,
            picked: 0,
        });
        self.open_form(form, window, cx);
    }

    fn ask_which_part(
        this: &WeakEntity<Self>,
        taken: Result<Shot, Failure>,
        cx: &mut AsyncWindowContext,
    ) {
        let _ = this.update_in(cx, |this, window, cx| match taken {
            Ok(shot) => {
                let room = window.viewport_size();
                let room = (
                    (f32::from(room.width) - 2. * AROUND.0).clamp(200., SHOWN.0),
                    (f32::from(room.height) - AROUND.1).clamp(120., SHOWN.1),
                );
                let dialog = ClippingDialog::new(shot, room, window.scale_factor());
                this.open_form(Form::ScreenClipping(dialog), window, cx);
            }
            Err(failure) => this.say_failure(&failure, cx),
        });
    }

    fn apply_screen_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::ScreenWindows(d)) = &self.forms.dialog else {
            return;
        };
        let (from, id) = (d.from.clone(), d.windows.get(d.picked).map(|w| w.id));
        self.close_form(window, cx);
        let Some(id) = id else {
            return;
        };
        // The window is asked to paint itself, and answers when it likes.
        let taken = async move { picture_of(from.window(id)?) };
        self.insert_when_taken(taken, window, cx);
    }

    fn close_clipping(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Form::ScreenClipping(d)) = &self.forms.dialog {
            cx.drop_image(d.image.clone(), Some(window));
        }
        self.close_form(window, cx);
    }

    fn apply_clipping(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::ScreenClipping(d)) = &self.forms.dialog else {
            return;
        };
        let (shot, part) = (d.shot.clone(), d.part());
        self.close_clipping(window, cx);
        let taken = async move {
            // The whole screen, a hundred megabytes of three large ones,
            // is let go before the part is written.
            let cut = shot.cropped(part).unwrap_or_else(|| (*shot).clone());
            drop(shot);
            picture_of(cut)
        };
        self.insert_when_taken(taken, window, cx);
    }

    pub(super) fn screen_windows_panel(
        &self,
        d: &WindowsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let rows: Vec<_> = d
            .windows
            .iter()
            .enumerate()
            .map(|(i, open)| {
                let picked = d.picked == i;
                let pick = move |this: &mut Self, cx: &mut Context<Self>| {
                    if let Some(Form::ScreenWindows(d)) = &mut this.forms.dialog {
                        d.picked = i;
                        cx.notify();
                    }
                };
                let option = dialog::option(
                    div(),
                    i,
                    open.title.clone(),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| pick(this, cx),
                );
                controls::list_row(option, picked, false)
                    .truncate()
                    .child(open.title.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            pick(this, cx);
                            if event.click_count >= 2 {
                                this.apply_screen_window(window, cx);
                            }
                        }),
                    )
            })
            .collect();
        let label = dialog::label("&Insert a picture of:");
        let list = widgets::list_box("Available Windows", PICK_LIST_H).children(rows);
        self.form_panel("Available Windows", PICK_W, window, cx)
            .child(column().gap_1().child(label).child(list))
            .child(dialog::buttons([
                dialog::default_button("Insert", cx, Self::apply_screen_window),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_screen_window(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    /// The screen, with what is dragged over in a frame.
    fn clipping_picture(d: &ClippingDialog, cx: &mut Context<Self>) -> Stateful<Div> {
        let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let (measured, pressed, dragged) = (place.clone(), place.clone(), place);
        let image = d.image.clone();
        let picture = canvas(
            move |at, _, _| measured.set(at),
            move |at, (), window, _| {
                let _ = window.paint_image(at, at, gpui::Corners::default(), image, 0, false);
            },
        );
        let (w, h) = d.size;
        let frame = d.frame().map(|[left, top, right, bottom]| {
            div()
                .absolute()
                .left(px(left * w))
                .top(px(top * h))
                .w(px((right - left) * w))
                .h(px((bottom - top) * h))
                .border_2()
                .border_color(colors::brand_stroke())
        });
        let [left, top, right, bottom] = d.part();
        let access = Access::new(gpui::accesskit::Role::Image, "Screen").value(format!(
            "{} by {} pixels",
            right - left,
            bottom - top
        ));
        access
            .apply(div().id("screen-clipping"))
            .debug_selector(|| "screen-clipping".to_owned())
            .relative()
            .w(px(w))
            .h(px(h))
            .cursor(CursorStyle::Crosshair)
            .child(picture.absolute().size_full())
            .children(frame)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let at = along(pressed.get(), event.position);
                    this.mark_clipping(cx, |marked| *marked = Some([at, at]));
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    let at = along(dragged.get(), event.position);
                    this.mark_clipping(cx, |marked| {
                        if let Some([_, to]) = marked {
                            *to = at;
                        }
                    });
                }
            }))
    }

    fn mark_clipping(
        &mut self,
        cx: &mut Context<Self>,
        mark: impl FnOnce(&mut Option<[(f32, f32); 2]>),
    ) {
        if let Some(Form::ScreenClipping(d)) = &mut self.forms.dialog {
            mark(&mut d.marked);
            cx.notify();
        }
    }

    pub(super) fn screen_clipping_panel(
        &self,
        d: &ClippingDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picture = Self::clipping_picture(d, cx);
        let say = "Drag over the part to insert. With nothing marked, all of the screen is.";
        let width = (d.size.0 + AROUND.0).max(PICK_W);
        self.form_panel("Screen Clipping", width, window, cx)
            .child(column().gap_1().child(say).child(picture))
            .child(dialog::buttons([
                dialog::default_button("Insert", cx, Self::apply_clipping),
                dialog::button("Cancel", cx, Self::close_clipping),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_clipping(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_clipping(window, cx)))
    }
}

fn picture_of(shot: Shot) -> Result<Picture, Failure> {
    let picture = shot.picture();
    picture.ok_or_else(|| Failure::Other("the picture can't be written".to_owned()))
}

#[cfg(test)]
mod tests;
