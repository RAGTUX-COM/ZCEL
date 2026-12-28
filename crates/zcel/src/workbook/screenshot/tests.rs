//! With made-up windows and a made-up screen: no test takes a picture of
//! a real one.

use std::sync::Mutex;

use gpui::accesskit::Role;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};
use zcel_core::{Book, DrawingKind};

use super::*;
use crate::workbook::a11y_shell::seen;
use crate::workbook::key_bindings;
use crate::workbook::screen::{Picked, Picker};

/// A system with two windows that writes down what it is asked.
#[derive(Default)]
struct Made {
    asked: Mutex<Vec<String>>,
}

fn shot(width: u32, height: u32) -> Shot {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| [x as u8, y as u8, 7, 255]));
    Shot::opaque(width, height, pixels.flatten().collect()).unwrap()
}

impl Windows for Made {
    fn list(&self, _: Option<isize>) -> Vec<OpenWindow> {
        self.asked.lock().unwrap().push("list".to_owned());
        [(1, "Notes"), (2, "R&D plan"), (3, "Closed since")]
            .map(|(id, title)| OpenWindow {
                id,
                title: title.to_owned(),
            })
            .to_vec()
    }

    fn window(&self, id: isize) -> Result<Shot, Failure> {
        self.asked.lock().unwrap().push(format!("window {id}"));
        match id {
            3 => Err(Failure::Gone),
            _ => Ok(shot(30 * id as u32, 20)),
        }
    }

    fn screen(&self) -> Result<Shot, Failure> {
        self.asked.lock().unwrap().push("screen".to_owned());
        Ok(shot(200, 100))
    }
}

/// A system whose own picker gives what it is told to.
struct Gives(Result<(u32, u32), Failure>);

impl Picker for Gives {
    fn pick(&self, _: Pick) -> Picked {
        let given = self.0.clone();
        Box::pin(async move { given.map(|(w, h)| shot(w, h).picture().unwrap()) })
    }
}

fn workbook(
    screen: Option<Screen>,
    cx: &mut TestAppContext,
) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(key_bindings());
        if let Some(screen) = screen {
            cx.set_global(screen);
        }
    });
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    (wb, vcx)
}

fn settle(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.executor().advance_clock(LEAVES * 2);
    vcx.run_until_parked();
}

/// The sizes of the pictures on the sheet.
fn pictures(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> Vec<(u32, u32)> {
    wb.read_with(vcx, |wb, _| {
        assert!(wb.forms.dialog.is_none());
        let sizes = wb.state.drawings().map(|d| match &d.kind {
            DrawingKind::Picture(object) => object.plain_picture().unwrap().pixel_size().unwrap(),
            _ => panic!("a picture"),
        });
        sizes.collect()
    })
}

fn notice(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> Option<String> {
    wb.read_with(vcx, |wb, _| wb.notice.as_ref().map(|n| n.text.clone()))
}

#[gpui::test]
fn a_window_is_chosen_by_its_title(cx: &mut TestAppContext) {
    let made = Arc::new(Made::default());
    let (wb, vcx) = workbook(Some(Screen::Lists(made.clone())), cx);
    settle(vcx);
    // Nothing is read before the command is chosen.
    wb.read_with(vcx, |wb, _| screenshot_menu(&wb.ribbon_facts_for_tests()));
    assert!(made.asked.lock().unwrap().is_empty());
    vcx.dispatch_action(ScreenshotWindow);
    settle(vcx);
    let options: Vec<String> = seen::last_frame()
        .into_iter()
        .filter(|a| a.role == Role::ListBoxOption)
        .map(|a| a.label.to_string())
        .collect();
    // The ribbon's cell styles are options too.
    assert_eq!(options[..3], ["Notes", "R&D plan", "Closed since"]);
    // Its titles alone were read, and one window is taken at the end.
    assert_eq!(*made.asked.lock().unwrap(), ["list"]);
    wb.update(vcx, |wb, _| {
        if let Some(Form::ScreenWindows(d)) = &mut wb.forms.dialog {
            d.picked = 1;
        }
    });
    vcx.simulate_keystrokes("enter");
    settle(vcx);
    assert_eq!(*made.asked.lock().unwrap(), ["list", "window 2"]);
    assert_eq!(pictures(&wb, vcx), [(60, 20)]);
    // One step.
    wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
    assert_eq!(pictures(&wb, vcx), []);
}

#[gpui::test]
fn a_window_closed_meanwhile_is_said(cx: &mut TestAppContext) {
    let (wb, vcx) = workbook(Some(Screen::Lists(Arc::new(Made::default()))), cx);
    vcx.dispatch_action(ScreenshotWindow);
    settle(vcx);
    wb.update(vcx, |wb, _| {
        if let Some(Form::ScreenWindows(d)) = &mut wb.forms.dialog {
            d.picked = 2;
        }
    });
    vcx.simulate_keystrokes("enter");
    settle(vcx);
    assert_eq!(pictures(&wb, vcx), []);
    assert_eq!(notice(&wb, vcx), Failure::Gone.said());
}

#[gpui::test]
fn a_long_title_stays_inside_the_list(cx: &mut TestAppContext) {
    struct Row;
    impl gpui::Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = controls::list_row(div().id("row"), false, false).child(controls::row_text(
                "A title far longer than its list ".repeat(9),
            ));
            div().w(px(200.)).child(row)
        }
    }
    let (_, vcx) = cx.add_window_view(|_, _| Row);
    vcx.run_until_parked();
    let text = vcx.debug_bounds("row-text").expect("shown");
    assert!(f32::from(text.size.width) <= 200., "{text:?}");
}

/// Where the screen is shown in the dialog. A dialog finds its place
/// under the title bar in its second frame.
fn shown(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Bounds<Pixels> {
    wb.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    vcx.debug_bounds("screen-clipping").expect("shown")
}

#[gpui::test]
fn a_part_of_the_screen_is_dragged_over(cx: &mut TestAppContext) {
    let made = Arc::new(Made::default());
    let (wb, vcx) = workbook(Some(Screen::Lists(made.clone())), cx);
    vcx.dispatch_action(ScreenClipping);
    settle(vcx);
    let at = shown(&wb, vcx);
    assert_eq!(
        (f32::from(at.size.width), f32::from(at.size.height)),
        (200., 100.)
    );
    let from = at.origin + point(px(150.), px(80.));
    let to = at.origin + point(px(50.), px(20.));
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    let said = seen::last_frame().into_iter().find(|a| a.label == "Screen");
    assert_eq!(
        said.and_then(|a| a.value).as_deref(),
        Some("100 by 60 pixels")
    );
    vcx.simulate_keystrokes("enter");
    settle(vcx);
    assert_eq!(pictures(&wb, vcx), [(100, 60)]);
    // Without a drag it is the whole screen; Escape leaves nothing.
    vcx.dispatch_action(ScreenClipping);
    settle(vcx);
    vcx.simulate_keystrokes("escape");
    settle(vcx);
    assert_eq!(pictures(&wb, vcx).len(), 1);
    vcx.dispatch_action(ScreenClipping);
    settle(vcx);
    vcx.simulate_keystrokes("enter");
    settle(vcx);
    assert_eq!(pictures(&wb, vcx), [(100, 60), (200, 100)]);
}

#[gpui::test]
fn nothing_is_captured_for_a_sheet_that_takes_no_picture(cx: &mut TestAppContext) {
    let made = Arc::new(Made::default());
    let (wb, vcx) = workbook(Some(Screen::Lists(made.clone())), cx);
    wb.update(vcx, |wb, cx| {
        wb.apply(cx, |s| {
            s.protect_sheet(zcel_core::SheetProtection::default(), "")
        });
    });
    vcx.dispatch_action(ScreenshotWindow);
    vcx.dispatch_action(ScreenClipping);
    settle(vcx);
    assert!(made.asked.lock().unwrap().is_empty());
    assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
}

#[gpui::test]
fn a_system_with_a_picker_gives_the_picture(cx: &mut TestAppContext) {
    let (wb, vcx) = workbook(Some(Screen::Picks(Arc::new(Gives(Ok((40, 30)))))), cx);
    vcx.dispatch_action(ScreenClipping);
    settle(vcx);
    assert_eq!(pictures(&wb, vcx), [(40, 30)]);
}

#[gpui::test]
fn what_the_system_refuses_is_said_plainly(cx: &mut TestAppContext) {
    let refused = Failure::Refused("Not allowed.");
    let (wb, vcx) = workbook(Some(Screen::Picks(Arc::new(Gives(Err(refused))))), cx);
    vcx.dispatch_action(ScreenshotWindow);
    settle(vcx);
    assert_eq!(notice(&wb, vcx).as_deref(), Some("Not allowed."));
    // What the person called off needs no word.
    vcx.update(|_, cx| {
        cx.set_global(Screen::Picks(Arc::new(Gives(Err(Failure::Cancelled)))));
    });
    wb.update(vcx, |wb, _| wb.notice = None);
    vcx.dispatch_action(ScreenshotWindow);
    settle(vcx);
    assert_eq!(notice(&wb, vcx), None);
    assert_eq!(pictures(&wb, vcx), []);
}

#[gpui::test]
fn a_test_without_a_screen_of_its_own_has_none(cx: &mut TestAppContext) {
    let (wb, vcx) = workbook(None, cx);
    vcx.dispatch_action(ScreenClipping);
    settle(vcx);
    assert!(notice(&wb, vcx).unwrap().contains("can't take screenshots"));
}

#[test]
fn a_large_screen_is_shown_as_large_as_there_is_room() {
    assert_eq!(shown_size((3840, 2160), (960., 560.)), (960., 540.));
    assert_eq!(shown_size((1080, 3840), (960., 560.)), (157.5, 560.));
    assert_eq!(shown_size((300, 200), (960., 560.)), (300., 200.));
}

/// A picker the person takes their time with.
struct Slow(gpui::BackgroundExecutor);

impl Picker for Slow {
    fn pick(&self, _: Pick) -> Picked {
        let timer = self.0.timer(Duration::from_secs(5));
        Box::pin(async move {
            timer.await;
            Ok(shot(40, 30).picture().unwrap())
        })
    }
}

fn slow(cx: &mut TestAppContext) -> Option<Screen> {
    Some(Screen::Picks(Arc::new(Slow(cx.executor()))))
}

/// What is typed while the picker is open is not cut short by the
/// picture, which comes once the entry is done.
#[gpui::test]
fn a_picture_waits_for_the_entry_under_way(cx: &mut TestAppContext) {
    let screen = slow(cx);
    let (wb, vcx) = workbook(screen, cx);
    vcx.dispatch_action(ScreenClipping);
    vcx.run_until_parked();
    vcx.simulate_input("=SU");
    vcx.executor().advance_clock(Duration::from_secs(6));
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert!(wb.state.editor().is_some(), "still typing");
        assert_eq!(wb.state.drawings().count(), 0);
    });
    vcx.simulate_keystrokes("escape");
    settle(vcx);
    assert_eq!(pictures(&wb, vcx), [(40, 30)]);
}

/// Nor is it lost to a dialog opened meanwhile.
#[gpui::test]
fn a_picture_waits_for_the_dialog_open(cx: &mut TestAppContext) {
    let screen = slow(cx);
    let (wb, vcx) = workbook(screen, cx);
    vcx.dispatch_action(ScreenClipping);
    vcx.run_until_parked();
    vcx.dispatch_action(crate::workbook::signature_line::InsertSignatureLine);
    vcx.executor().advance_clock(Duration::from_secs(6));
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert!(matches!(wb.forms.dialog, Some(Form::Signature(_))));
        assert_eq!(wb.state.drawings().count(), 0);
    });
    vcx.simulate_keystrokes("escape");
    settle(vcx);
    assert_eq!(pictures(&wb, vcx), [(40, 30)]);
}

/// A picture asked for in one workbook is not put in another.
#[gpui::test]
fn a_picture_is_not_put_in_another_workbook(cx: &mut TestAppContext) {
    let folder = crate::test_folder::Folder::new("screenshot");
    let file = folder.join("Other.xlsx");
    let book = Book::new();
    zcel_io::save(&book, book.first_sheet(), &file).unwrap();
    let screen = slow(cx);
    let (wb, vcx) = workbook(screen, cx);
    vcx.dispatch_action(ScreenClipping);
    vcx.run_until_parked();
    wb.update_in(vcx, |wb, window, cx| {
        wb.load_in_place(file.clone(), window, cx);
    });
    vcx.run_until_parked();
    assert_eq!(wb.read_with(vcx, |wb, _| wb.path.clone()), Some(file));
    vcx.executor().advance_clock(Duration::from_secs(6));
    settle(vcx);
    assert_eq!(pictures(&wb, vcx), []);
    assert!(!wb.read_with(vcx, |wb, _| wb.is_dirty()));
    assert!(notice(&wb, vcx).unwrap().contains("another workbook"));
}
