//! The commands of the View tab's Window group that see to several
//! windows: Arrange All, Hide and Unhide, View Side by Side with
//! Synchronous Scrolling and Reset Window Position, and Switch Windows.
//! Where the windows go is Excel's, measured (the tests have its
//! numbers). What the windows know of each other (which are hidden, which
//! two are side by side, which was used last) is the application's
//! ([`Desk`]); moving and hiding them is the system's (`window_place.rs`),
//! which zcel asks on Windows only: GPUI has no call for it, so elsewhere
//! these commands are disabled.
#![cfg_attr(not(windows), allow(dead_code))]

use gpui::{
    AnyWindowHandle, App, Context, Div, Global, MenuItem, MouseButton, MouseDownEvent,
    SharedString, Stateful, Window, WindowHandle, WindowId, actions, div, prelude::*,
};
use zcel_core::{Axis, CellRef};

use super::dialog_field::{column, framed};
use super::document::{self, Notice};
use super::forms::Form;
#[cfg(windows)]
use super::window_place::{Lay, Native};
use super::{Cancel, Confirm, Workbook, controls, dialog, widgets};

actions!(
    zcel,
    [
        ArrangeAll,
        HideWindow,
        UnhideWindow,
        ViewSideBySide,
        SynchronousScrolling,
        ResetWindowPosition,
    ]
);

/// Brings another window forward: an item of Switch Windows.
#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = zcel, no_json)]
pub struct SwitchWindow {
    pub window: u64,
}

/// Whether zcel can move and hide its windows here.
const CAN_PLACE: bool = cfg!(any(windows, test));

const ARRANGE_W: f32 = 212.;
const PICK_W: f32 = 310.;
const PICK_LIST_H: f32 = 116.;
/// How far each window of a cascade is from the one behind it, in pixels
/// at 100%: Excel's 35 by 40 at 175%.
const CASCADE: (f32, f32) = (20., 23.);

/// A window's place on the screen, in the screen's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The arrangements of the Arrange Windows dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arrangement {
    Tiled,
    Horizontal,
    Vertical,
    Cascade,
}

/// `length` in `count` parts, as start and size: each is an equal part of
/// `shared` but the last, which has the rest.
fn parts(length: i32, shared: i32, count: i32) -> impl Iterator<Item = (i32, i32)> {
    let size = shared / count;
    (0..count).map(move |i| {
        let start = i * size;
        let end = if i + 1 == count { length } else { start + size };
        (start, end - start)
    })
}

/// Where `count` windows go in the free part `area` of a screen of scale
/// `scale`, the active one first and then the others by last use. As in
/// Excel they reach a pixel over the area's edges.
fn arranged(how: Arrangement, area: Place, count: usize, scale: f32) -> Vec<Place> {
    // It shares out the area without that pixel, but for the rows of tiled
    // windows.
    let (wide, high) = (area.w, area.h);
    let area = Place {
        x: area.x - 1,
        y: area.y - 1,
        w: area.w + 2,
        h: area.h + 2,
    };
    let n = count as i32;
    if n == 0 {
        return Vec::new();
    }
    let columns = match how {
        Arrangement::Horizontal => 1,
        Arrangement::Vertical => n,
        // The smallest square that holds them, filled column by column;
        // the last columns have one more when it does not come out even.
        Arrangement::Tiled => (1..=n).find(|c| c * c >= n).unwrap_or(n),
        Arrangement::Cascade => {
            let step = (
                (CASCADE.0 * scale).round() as i32,
                (CASCADE.1 * scale).round() as i32,
            );
            // Many windows start again from the corner before they are
            // too small.
            let turns = (area.w / (2 * step.0)).min(area.h / (2 * step.1)).max(1);
            let deepest = (n - 1).min(turns - 1);
            return (0..n)
                .map(|i| {
                    let depth = (n - 1 - i) % turns;
                    Place {
                        x: area.x + depth * step.0,
                        y: area.y + depth * step.1,
                        w: area.w - deepest * step.0,
                        h: area.h - deepest * step.1,
                    }
                })
                .collect();
        }
    };
    let taller = n % columns;
    let high = if how == Arrangement::Tiled {
        area.h
    } else {
        high
    };
    parts(area.w, wide, columns)
        .enumerate()
        .flat_map(|(c, (x, w))| {
            let rows = n / columns + i32::from(c as i32 >= columns - taller);
            parts(area.h, high, rows).map(move |(y, h)| Place {
                x: area.x + x,
                y: area.y + y,
                w,
                h,
            })
        })
        .collect()
}

/// Two windows side by side.
struct Pair {
    windows: [WindowId; 2],
    /// Synchronous Scrolling.
    scrolls: bool,
    /// How many rows and columns further down and right the second was
    /// scrolled than the first when that was switched on: they stay so
    /// far apart, as in Excel.
    apart: (i64, i64),
    /// How they lay before, to put them back.
    #[cfg(windows)]
    before: Vec<(Native, Lay)>,
}

/// What the windows know of each other.
#[derive(Default)]
pub(super) struct Desk {
    /// The windows by last use, the active one first.
    recent: Vec<WindowId>,
    hidden: Vec<WindowId>,
    /// What each window is called, by the order they were opened. Each
    /// says its own: a window that read another's workbook while it is
    /// drawn would become that workbook's window to GPUI
    /// (`App::with_window`), and what the workbook does later would be
    /// done to the wrong one.
    titles: Vec<(WindowId, SharedString)>,
    /// Which file each window has, and those its links lead to, by path
    /// (`workbook_links.rs`): said by each window too.
    books: Vec<DeskBook>,
    pair: Option<Pair>,
    /// Where the tests' windows were last put.
    #[cfg(test)]
    put: Vec<(WindowId, Place)>,
}

/// A window's workbook as links find it.
#[derive(Debug, Clone, PartialEq)]
struct DeskBook {
    window: WindowId,
    path: Option<String>,
    links: Vec<String>,
}

impl Global for Desk {}

impl Desk {
    fn is_hidden(&self, window: WindowId) -> bool {
        self.hidden.contains(&window)
    }

    fn has_pair(&self, window: WindowId) -> bool {
        self.pair
            .as_ref()
            .is_some_and(|p| p.windows.contains(&window))
    }
}

/// What a window's ribbon shows of the others.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowFacts {
    /// zcel can move and hide windows here.
    pub can_place: bool,
    /// The windows shown, by the order they were opened: their titles,
    /// and whether it is this one.
    pub shown: Vec<(SharedString, u64, bool)>,
    /// Some window is hidden.
    pub hidden: bool,
    /// This window is side by side with another, and whether the two
    /// scroll together.
    pub paired: bool,
    pub scrolls: bool,
}

/// The items of Switch Windows.
pub fn switch_menu(windows: &WindowFacts) -> Vec<MenuItem> {
    windows
        .shown
        .iter()
        .enumerate()
        .map(|(i, (title, window, here))| {
            let name = format!("{} {title}", i + 1);
            MenuItem::action(name, SwitchWindow { window: *window }).checked(*here)
        })
        .collect()
}

/// The windows of workbooks, but the one `cx` is updating.
fn workbooks(cx: &App) -> Vec<WindowHandle<Workbook>> {
    let mut all: Vec<_> = cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Workbook>())
        .collect();
    all.sort_by_key(|w| w.window_id().as_u64());
    all
}

/// Says which file `window` has and which its links lead to; every window
/// is drawn again when that is news. Returns the files the others have.
pub(super) fn say_book(
    cx: &mut App,
    window: WindowId,
    path: Option<String>,
    links: Vec<String>,
) -> Vec<String> {
    let desk = cx.default_global::<Desk>();
    let said = DeskBook {
        window,
        path,
        links,
    };
    let news = match desk.books.iter_mut().find(|b| b.window == window) {
        Some(had) if *had == said => false,
        Some(had) => {
            *had = said;
            true
        }
        None => {
            desk.books.push(said);
            true
        }
    };
    let others = desk.books.iter().filter(|b| b.window != window);
    let open = others.filter_map(|b| b.path.clone()).collect();
    if news {
        cx.defer(redraw_all);
    }
    open
}

/// Whether the links of a window other than `window` lead to `path`.
pub(super) fn is_read_by_others(cx: &mut App, window: WindowId, path: &str) -> bool {
    let desk = cx.default_global::<Desk>();
    desk.books.iter().filter(|b| b.window != window).any(|b| {
        b.links
            .iter()
            .any(|l| super::workbook_links::same_text(l, path))
    })
}

/// Draws every window again: its Window group shows what changed.
fn redraw_all(cx: &mut App) {
    for handle in workbooks(cx) {
        let _ = handle.update(cx, |_, _, cx| cx.notify());
    }
}

/// The window shown that was opened next after `here`, or before it, the
/// first following the last. Nothing when it is the only one.
pub(super) fn window_beside(
    cx: &App,
    here: WindowHandle<Workbook>,
    next: bool,
) -> Option<WindowHandle<Workbook>> {
    let mut shown = workbooks(cx);
    shown.retain(|w| *w == here || !is_hidden(*w, cx));
    let at = shown.iter().position(|w| *w == here)?;
    let step = if next { 1 } else { shown.len() - 1 };
    let other = shown[(at + step) % shown.len()];
    (other != here).then_some(other)
}

/// The windows shown and not minimized, the active one (`front`) first
/// and then by last use; with `book`, those on its workbook alone.
fn by_use(cx: &mut App, front: WindowId, book: bool) -> Vec<WindowHandle<Workbook>> {
    let all = workbooks(cx);
    let first = all.iter().find(|w| w.window_id() == front).copied();
    let mut found: Vec<WindowHandle<Workbook>> = all
        .into_iter()
        .filter(|w| !is_hidden(*w, cx))
        .filter(|w| {
            !book
                || w.window_id() == front
                || first.is_some_and(|first| {
                    let (Ok(a), Ok(b)) = (w.read(cx), first.read(cx)) else {
                        return false;
                    };
                    a.shares_book_with(b)
                })
        })
        .collect();
    #[cfg(windows)]
    found.retain(|w| {
        w.window_id() == front
            || !w
                .update(cx, |_, window, _| {
                    native(window).is_some_and(Native::is_minimized)
                })
                .unwrap_or(false)
    });
    let recent = cx.default_global::<Desk>().recent.clone();
    let rank = |w: &WindowHandle<Workbook>| {
        let id = w.window_id();
        let used = recent.iter().position(|r| *r == id);
        (id != front, used.unwrap_or(usize::MAX))
    };
    found.sort_by_key(rank);
    found
}

/// The system's window. A test's has none.
#[cfg(windows)]
pub(super) fn native(window: &Window) -> Option<Native> {
    if cfg!(test) {
        return None;
    }
    Native::of(window)
}

/// Puts `windows` where `how` has them, on the screen of the first.
fn put_all(cx: &mut App, windows: &[WindowHandle<Workbook>], how: Arrangement) {
    #[cfg(test)]
    {
        let area = Place {
            x: 0,
            y: 0,
            w: 1920,
            h: 1040,
        };
        let places = arranged(how, area, windows.len(), 1.);
        let ids = windows.iter().map(|w| w.window_id());
        cx.default_global::<Desk>().put = ids.zip(places).collect();
    }
    #[cfg(windows)]
    {
        let mut scale = 1.;
        let mut natives = Vec::new();
        for (i, handle) in windows.iter().enumerate() {
            let _ = handle.update(cx, |_, window, _| {
                if i == 0 {
                    scale = window.scale_factor();
                }
                natives.extend(native(window));
            });
        }
        let Some(area) = natives.first().and_then(|w| w.work_area()) else {
            return;
        };
        let places = arranged(how, area, natives.len(), scale);
        cx.spawn(async move |_| {
            // The first last, so that it is on top.
            for (window, place) in natives.into_iter().zip(places).rev() {
                window.put(place);
            }
        })
        .detach();
    }
    #[cfg(not(any(windows, test)))]
    let _ = (cx, windows, how);
}

/// Shows or hides the system's window of `handle`.
fn show_native(cx: &mut App, handle: WindowHandle<Workbook>, shown: bool) {
    #[cfg(windows)]
    if let Ok(Some(window)) = handle.update(cx, |_, window, _| native(window)) {
        cx.spawn(async move |cx| {
            window.show(shown);
            if shown && !window.activate() {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
        })
        .detach();
    }
    #[cfg(not(windows))]
    let _ = (cx, handle, shown);
}

/// Gives the keyboard to `handle`. GPUI's own way presses Alt for Windows
/// to allow it, which shows the ribbon's KeyTips, so it is only the
/// second choice.
fn activate(cx: &mut App, handle: WindowHandle<Workbook>) {
    #[cfg(windows)]
    if let Ok(Some(window)) = handle.update(cx, |_, window, _| native(window)) {
        cx.spawn(async move |cx| {
            if !window.activate() {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
        })
        .detach();
        return;
    }
    let _ = handle.update(cx, |_, window, _| window.activate_window());
}

/// Brings a window forward, showing it if it was hidden.
pub(super) fn bring_forward(handle: WindowHandle<Workbook>, cx: &mut App) {
    let desk = cx.default_global::<Desk>();
    let id = handle.window_id();
    if desk.is_hidden(id) {
        desk.hidden.retain(|w| *w != id);
        show_native(cx, handle, true);
        redraw_all(cx);
    } else {
        activate(cx, handle);
    }
}

/// Whether the window is hidden (View > Hide).
pub(super) fn is_hidden(handle: WindowHandle<Workbook>, cx: &App) -> bool {
    cx.try_global::<Desk>()
        .is_some_and(|desk| desk.is_hidden(handle.window_id()))
}

/// Hides a window. The one used before it comes forward; when none is
/// left a new empty workbook takes its place, where Excel shows a window
/// without any, so that Unhide can be reached.
fn hide(cx: &mut App, handle: WindowHandle<Workbook>) {
    let id = handle.window_id();
    if cx.default_global::<Desk>().has_pair(id) {
        end_pair(cx);
    }
    let desk = cx.default_global::<Desk>();
    if desk.is_hidden(id) {
        return;
    }
    desk.hidden.push(id);
    let next = by_use(cx, id, false).into_iter().next();
    show_native(cx, handle, false);
    match next {
        Some(next) => bring_forward(next, cx),
        // One minimized stays so, as in Excel.
        None if workbooks(cx).iter().any(|w| !is_hidden(*w, cx)) => {}
        None => document::open_window(cx, zcel_core::Book::new(), None, None),
    }
    redraw_all(cx);
}

/// Puts `front` and `other` side by side: one over the other, as Excel
/// has them.
fn start_pair(cx: &mut App, front: WindowHandle<Workbook>, other: WindowHandle<Workbook>) {
    let pair = [front, other];
    #[cfg(windows)]
    let before = pair
        .iter()
        .filter_map(|w| w.update(cx, |_, window, _| native(window)).ok().flatten())
        .filter_map(|w| Some((w, w.lay()?)))
        .collect();
    cx.default_global::<Desk>().pair = Some(Pair {
        windows: pair.map(|w| w.window_id()),
        scrolls: true,
        apart: (0, 0),
        #[cfg(windows)]
        before,
    });
    start_scrolls(cx, pair);
    put_all(cx, &pair, Arrangement::Horizontal);
    redraw_all(cx);
}

/// Ends View Side by Side: the two windows go back where they were.
fn end_pair(cx: &mut App) {
    let Some(pair) = cx.default_global::<Desk>().pair.take() else {
        return;
    };
    #[cfg(windows)]
    cx.spawn(async move |_| {
        for (window, lay) in pair.before.into_iter().rev() {
            window.lay_back(lay);
        }
    })
    .detach();
    #[cfg(not(windows))]
    let _ = pair;
    redraw_all(cx);
}

/// Where each of the pair is scrolled to now is where it starts from:
/// only what is scrolled from here on is scrolled in the other, by as
/// much.
fn start_scrolls(cx: &mut App, windows: [WindowHandle<Workbook>; 2]) {
    let [first, second] = windows.map(|handle| {
        let seen = handle.update(cx, |wb, _, _| {
            let now = wb.scroll_now();
            wb.scroll_seen = Some(now);
            now.0
        });
        seen.unwrap_or(CellRef::new(0, 0))
    });
    if let Some(pair) = &mut cx.default_global::<Desk>().pair {
        pair.apart = (
            i64::from(second.row) - i64::from(first.row),
            i64::from(second.col) - i64::from(first.col),
        );
    }
}

/// A window has closed: the desk forgets it. With only hidden windows
/// left zcel quits, which asks about what is not saved in them.
pub fn window_closed(cx: &mut App) {
    let open: Vec<WindowId> = cx
        .windows()
        .iter()
        .map(AnyWindowHandle::window_id)
        .collect();
    if open.is_empty() {
        cx.quit();
        return;
    }
    let desk = cx.default_global::<Desk>();
    let gone = |w: &WindowId| !open.contains(w);
    desk.recent.retain(|w| !gone(w));
    desk.hidden.retain(|w| !gone(w));
    desk.titles.retain(|(w, _)| !gone(w));
    desk.books.retain(|b| !gone(&b.window));
    let lost = desk
        .pair
        .as_ref()
        .is_some_and(|p| p.windows.iter().any(gone));
    let all_hidden = open.iter().all(|w| desk.is_hidden(*w));
    if lost {
        end_pair(cx);
    }
    if all_hidden {
        document::quit(cx);
    } else {
        redraw_all(cx);
    }
}

/// The Arrange Windows dialog.
pub(super) struct ArrangeDialog {
    how: Arrangement,
    /// Windows of active workbook.
    book: bool,
}

/// A list of windows to choose one from: Unhide, and View Side by Side
/// with more than two windows open.
pub(super) struct PickWindow {
    unhide: bool,
    windows: Vec<(SharedString, WindowHandle<Workbook>)>,
    picked: usize,
}

impl Workbook {
    pub(super) fn arrange_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ArrangeAll, window, cx| {
            if CAN_PLACE {
                let form = Form::ArrangeWindows(ArrangeDialog {
                    how: Arrangement::Tiled,
                    book: false,
                });
                this.open_form(form, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &HideWindow, window, cx| {
            // What is being typed is entered, or kept to be corrected.
            if CAN_PLACE && !this.is_modal() && this.commit_entry(cx) {
                this.with_window(window, cx, hide);
            }
        }))
        .on_action(cx.listener(|this, _: &UnhideWindow, window, cx| {
            this.pick_window(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewSideBySide, window, cx| {
            this.toggle_side_by_side(window, cx);
        }))
        .on_action(cx.listener(|_, _: &SynchronousScrolling, _, cx| {
            cx.defer(|cx| {
                if let Some(pair) = &mut cx.default_global::<Desk>().pair {
                    pair.scrolls = !pair.scrolls;
                    let ids = pair.windows;
                    let all = workbooks(cx);
                    let found = |id| all.iter().find(|w| w.window_id() == id).copied();
                    if let [Some(first), Some(second)] = ids.map(found) {
                        start_scrolls(cx, [first, second]);
                    }
                    redraw_all(cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &ResetWindowPosition, window, cx| {
            this.with_window(window, cx, |cx, here| {
                let desk = cx.default_global::<Desk>();
                let Some(ids) = desk.pair.as_ref().map(|p| p.windows) else {
                    return;
                };
                if !ids.contains(&here.window_id()) {
                    return;
                }
                let mut both = workbooks(cx);
                both.retain(|w| ids.contains(&w.window_id()));
                both.sort_by_key(|w| *w != here);
                put_all(cx, &both, Arrangement::Horizontal);
            });
        }))
        .on_action(cx.listener(|_, to: &SwitchWindow, _, cx| {
            let to = to.window;
            cx.defer(move |cx| {
                let found = workbooks(cx)
                    .into_iter()
                    .find(|w| w.window_id().as_u64() == to);
                if let Some(handle) = found {
                    bring_forward(handle, cx);
                }
            });
        }))
    }

    /// Enters what is being typed, for the other windows on the book too:
    /// a window that is hidden is not drawn again to hand it over.
    /// Returns whether that could be.
    fn commit_entry(&mut self, cx: &mut Context<Self>) -> bool {
        let mut entered = true;
        self.apply(cx, |s| entered = s.commit());
        entered
    }

    /// Runs `f` with this window once it is no longer being updated, so
    /// that it is a window like the others.
    pub(super) fn with_window(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut App, WindowHandle<Self>) + 'static,
    ) {
        if let Some(here) = window.window_handle().downcast::<Self>() {
            cx.defer(move |cx| f(cx, here));
        }
    }

    /// View Side by Side: ends it when this window is of the pair, else
    /// starts it with the only other window shown, or asks with which.
    fn toggle_side_by_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !CAN_PLACE || self.is_modal() {
            return;
        }
        let here = window.window_handle().window_id();
        if cx.default_global::<Desk>().has_pair(here) {
            cx.defer(end_pair);
            return;
        }
        self.pick_window(false, window, cx);
    }

    /// Asks which window to unhide, or to put beside this one; that is
    /// not asked when there is one to choose.
    fn pick_window(&mut self, unhide: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().window_id();
        let windows: Vec<(SharedString, WindowHandle<Self>)> = workbooks(cx)
            .into_iter()
            .filter(|w| w.window_id() != here && is_hidden(*w, cx) == unhide)
            .filter_map(|w| {
                let wb = w.read(cx).ok()?;
                Some((
                    format!("{}{}", wb.display_name(), wb.window_number()).into(),
                    w,
                ))
            })
            .collect();
        match windows[..] {
            [] => {}
            [(_, other)] if !unhide => {
                self.with_window(window, cx, move |cx, here| pair_up(cx, here, other));
            }
            _ => {
                let form = Form::PickWindow(PickWindow {
                    unhide,
                    windows,
                    picked: 0,
                });
                self.open_form(form, window, cx);
            }
        }
    }

    fn edit_arrange(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ArrangeDialog)) {
        if let Some(Form::ArrangeWindows(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::ArrangeWindows(d)) = &self.forms.dialog else {
            return;
        };
        let (how, book) = (d.how, d.book);
        self.close_form(window, cx);
        self.with_window(window, cx, move |cx, here| {
            let windows = by_use(cx, here.window_id(), book);
            put_all(cx, &windows, how);
        });
    }

    fn apply_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::PickWindow(d)) = &self.forms.dialog else {
            return;
        };
        let (unhide, picked) = (d.unhide, d.windows.get(d.picked).map(|(_, w)| *w));
        self.close_form(window, cx);
        let Some(other) = picked else {
            return;
        };
        self.with_window(window, cx, move |cx, here| {
            if unhide {
                bring_forward(other, cx);
            } else {
                pair_up(cx, here, other);
            }
        });
    }

    pub(super) fn arrange_panel(
        &self,
        d: &ArrangeDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let choices = [
            ("&Tiled", Arrangement::Tiled),
            ("H&orizontal", Arrangement::Horizontal),
            ("&Vertical", Arrangement::Vertical),
            ("&Cascade", Arrangement::Cascade),
        ]
        .map(|(label, how)| {
            dialog::choice(label, d.how == how, cx, move |this, _, cx| {
                this.edit_arrange(cx, |d| d.how = how);
            })
        });
        let choices = dialog::group("Arrange", choices)
            .flex_col()
            .items_start()
            .gap_0p5();
        let book = dialog::checkbox("&Windows of active workbook", d.book, cx, |this, _, cx| {
            this.edit_arrange(cx, |d| d.book = !d.book);
        });
        self.form_panel("Arrange Windows", ARRANGE_W, window, cx)
            .child(framed("Arrange", choices))
            .child(div().mt_2().child(book))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_arrange),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_arrange(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    pub(super) fn pick_window_panel(
        &self,
        d: &PickWindow,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (title, label) = if d.unhide {
            ("Unhide", "&Unhide workbook:")
        } else {
            ("Compare Side by Side", "Compare Side by Side &with:")
        };
        let rows: Vec<_> = d
            .windows
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                let picked = d.picked == i;
                let pick = move |this: &mut Self, cx: &mut Context<Self>| {
                    if let Some(Form::PickWindow(d)) = &mut this.forms.dialog {
                        d.picked = i;
                        cx.notify();
                    }
                };
                let option = dialog::option(
                    div(),
                    i,
                    name.clone(),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| pick(this, cx),
                );
                controls::list_row(option, picked, false)
                    .truncate()
                    .child(name.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            pick(this, cx);
                            if event.click_count >= 2 {
                                this.apply_pick(window, cx);
                            }
                        }),
                    )
            })
            .collect();
        let label = dialog::label(label);
        let list = widgets::list_box("Windows", PICK_LIST_H).children(rows);
        self.form_panel(title, PICK_W, window, cx)
            .child(column().gap_1().child(label).child(list))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_pick),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_pick(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    /// What this window is scrolled and zoomed to.
    fn scroll_now(&self) -> (CellRef, f32) {
        (self.state.origin(), self.state.zoom())
    }

    /// Before the window is drawn: notes that it is the one used last,
    /// reads what its ribbon shows of the others, and scrolls the window
    /// beside it as this one was scrolled.
    pub(super) fn settle_desk(&mut self, window: &Window, cx: &mut Context<Self>) {
        let here = window.window_handle().window_id();
        let desk = cx.default_global::<Desk>();
        if window.is_window_active() && desk.recent.first() != Some(&here) {
            desk.recent.retain(|w| *w != here);
            desk.recent.insert(0, here);
        }
        let paired = desk.has_pair(here);
        let other = desk.pair.as_ref().filter(|p| paired && p.scrolls).map(|p| {
            let (rows, cols) = p.apart;
            match p.windows {
                [first, second] if first == here => (second, (rows, cols)),
                [first, _] => (first, (-rows, -cols)),
            }
        });
        let hidden = !desk.hidden.is_empty();
        let mine = format!("{}{}", self.display_name(), self.window_number());
        let said = desk.titles.iter_mut().find(|(w, _)| *w == here);
        let renamed = match said {
            Some((_, title)) if *title == mine => false,
            Some((_, title)) => {
                *title = mine.into();
                true
            }
            None => {
                desk.titles.push((here, mine.into()));
                desk.titles.sort_by_key(|(w, _)| w.as_u64());
                true
            }
        };
        if renamed {
            cx.defer(redraw_all);
        }
        let desk = cx.default_global::<Desk>();
        let shown = desk
            .titles
            .iter()
            .filter(|(w, _)| !desk.is_hidden(*w))
            .map(|(w, title)| (title.clone(), w.as_u64(), *w == here))
            .collect();
        self.window_facts = WindowFacts {
            can_place: CAN_PLACE,
            shown,
            hidden,
            paired,
            scrolls: other.is_some(),
        };
        let now = self.scroll_now();
        let seen = self.scroll_seen.replace(now);
        let Some((other, (rows, cols))) = other.filter(|_| seen.is_some_and(|s| s != now)) else {
            return;
        };
        // As far as the sheet goes; coming back they are as far apart
        // again.
        let (origin, zoom) = now;
        let line = |at: u32, by: i64| (i64::from(at) + by).max(0) as u32;
        let to = (
            CellRef::new(line(origin.row, rows), line(origin.col, cols)),
            zoom,
        );
        cx.defer(move |cx| {
            let found = workbooks(cx).into_iter().find(|w| w.window_id() == other);
            if let Some(handle) = found {
                let _ = handle.update(cx, |wb, _, cx| wb.scroll_as(to, cx));
            }
        });
    }

    /// Scrolls and zooms along with the window beside this one.
    fn scroll_as(&mut self, (origin, zoom): (CellRef, f32), cx: &mut Context<Self>) {
        self.state.set_zoom(zoom);
        self.state.scroll_to(Axis::Rows, origin.row);
        self.state.scroll_to(Axis::Cols, origin.col);
        // It is not this window's doing, to be handed back.
        self.scroll_seen = Some(self.scroll_now());
        cx.notify();
    }
}

/// Puts `other` beside `here`, or says why not.
fn pair_up(cx: &mut App, here: WindowHandle<Workbook>, other: WindowHandle<Workbook>) {
    // The other may have closed while the dialog asked.
    if other.read(cx).is_err() {
        let _ = here.update(cx, |wb, _, cx| {
            wb.notice = Some(Notice::info("That window has been closed."));
            cx.notify();
        });
        return;
    }
    end_pair(cx);
    start_pair(cx, here, other);
}

#[cfg(test)]
mod tests;
