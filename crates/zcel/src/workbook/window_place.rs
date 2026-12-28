//! Where a window is on the screen and whether it is shown, on Windows,
//! where GPUI can only resize one: moving a window and putting it back,
//! hiding it and showing it again, for the Window group of the View tab
//! (`arrange.rs`). Everything is in the pixels of the screen, as Windows
//! has it.
//!
//! A call here that moves, shows or hides a window sends it messages,
//! which GPUI answers by updating the application. So none is made while
//! the application is being updated: `arrange.rs` makes them from a task
//! of its own, as GPUI does with its. The module is built on Windows
//! only.
// The Win32 calls have no safe wrapper in the standard library, in
// `windows-sys` or in the `windows` crate, and GPUI makes none of them.
#![allow(unsafe_code)]

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, HWND_TOP, IsIconic, IsWindow, IsZoomed, SW_HIDE, SW_RESTORE,
    SW_SHOW, SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    SWP_NOACTIVATE, SetForegroundWindow, SetWindowPlacement, SetWindowPos, ShowWindow,
    WINDOWPLACEMENT,
};

use super::arrange::Place;

/// A window GPUI made, by the system's handle. The window can close while
/// this is held: every call then fails and does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Native(isize);

/// How a window lay, to put it back: its place when it is neither
/// minimized nor maximized, and which of these it was.
#[derive(Clone, Copy)]
pub(super) struct Lay(WINDOWPLACEMENT);

impl Native {
    pub(super) fn of(window: &Window) -> Option<Self> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(raw) => Some(Self(raw.hwnd.get())),
            _ => None,
        }
    }

    /// The handle as a number.
    pub(super) fn id(self) -> isize {
        self.0
    }

    fn hwnd(self) -> HWND {
        self.0 as HWND
    }

    fn exists(self) -> bool {
        // SAFETY: `IsWindow` takes any value for a handle and only says
        // whether it is one.
        unsafe { IsWindow(self.hwnd()) != 0 }
    }

    pub(super) fn is_minimized(self) -> bool {
        // SAFETY: takes the handle by value and reads the window's state;
        // of a handle that is no longer one it says no.
        unsafe { IsIconic(self.hwnd()) != 0 }
    }

    /// The part of the window's screen that is free of the taskbar.
    pub(super) fn work_area(self) -> Option<Place> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..MONITORINFO::default()
        };
        // SAFETY: `MonitorFromWindow` takes the handle by value and with
        // this flag always names a monitor. `GetMonitorInfoW` writes to
        // `info`, a local that outlives the call and whose `cbSize` says
        // how large it is, as the call asks.
        let found = unsafe {
            let monitor = MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info)
        };
        (found != 0).then(|| place_of(info.rcWork))
    }

    fn place(self) -> Option<Place> {
        let mut rect = RECT::default();
        // SAFETY: writes the window's bounds to `rect`, a local that
        // outlives the call; it fails for a handle that is not one.
        let found = unsafe { GetWindowRect(self.hwnd(), &mut rect) };
        (found != 0).then(|| place_of(rect))
    }

    /// Puts the window at `place`, above the other windows but without
    /// the keyboard. A maximized or minimized one is restored first.
    pub(super) fn put(self, place: Place) {
        if !self.exists() {
            return;
        }
        // Going to a screen of another scale the window is resized on the
        // way for that scale, so it is put there again.
        for _ in 0..2 {
            // SAFETY: each call takes the handle and numbers by value.
            // They send the window messages, which its own procedure
            // answers on this thread, the one that made it; the
            // application is not being updated meanwhile (see the head of
            // the module), so GPUI can answer.
            unsafe {
                if IsIconic(self.hwnd()) != 0 {
                    ShowWindow(self.hwnd(), SW_SHOWNOACTIVATE);
                }
                // One minimized from there comes back maximized.
                if IsZoomed(self.hwnd()) != 0 {
                    ShowWindow(self.hwnd(), SW_SHOWNOACTIVATE);
                }
                SetWindowPos(
                    self.hwnd(),
                    HWND_TOP,
                    place.x,
                    place.y,
                    place.w,
                    place.h,
                    SWP_NOACTIVATE,
                );
            }
            if self.place() == Some(place) {
                break;
            }
        }
    }

    /// How the window lies now, for [`Native::lay_back`].
    pub(super) fn lay(self) -> Option<Lay> {
        let mut lay = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..WINDOWPLACEMENT::default()
        };
        // SAFETY: writes to `lay`, a local that outlives the call and
        // whose `length` says how large it is, as the call asks.
        let found = unsafe { GetWindowPlacement(self.hwnd(), &mut lay) };
        (found != 0).then_some(Lay(lay))
    }

    /// Makes the window the one with the keyboard, restored if it was
    /// minimized. Returns whether Windows let zcel, which it does while
    /// another window of zcel's has it.
    pub(super) fn activate(self) -> bool {
        // SAFETY: each call takes the handle by value and sends messages
        // that the window's procedure answers on this thread, the
        // application not being updated meanwhile, as in `put`.
        self.exists()
            && unsafe {
                if IsIconic(self.hwnd()) != 0 {
                    ShowWindow(self.hwnd(), SW_RESTORE);
                }
                SetForegroundWindow(self.hwnd()) != 0
            }
    }

    /// Puts the window back as it lay. The keyboard stays where it is,
    /// but that a window maximized again takes it: Windows has no other
    /// way to maximize one.
    pub(super) fn lay_back(self, mut lay: Lay) {
        lay.0.showCmd = match lay.0.showCmd as i32 {
            SW_SHOWNORMAL => SW_SHOWNOACTIVATE as u32,
            SW_SHOWMINIMIZED => SW_SHOWMINNOACTIVE as u32,
            other => other as u32,
        };
        if self.exists() {
            // SAFETY: reads `lay`, a local that outlives the call and is
            // as `GetWindowPlacement` filled it, `length` included. Its
            // messages are answered as in `put`.
            unsafe {
                SetWindowPlacement(self.hwnd(), &lay.0);
            }
        }
    }

    /// Shows the window or takes it off the screen and the taskbar.
    pub(super) fn show(self, shown: bool) {
        if self.exists() {
            let how = if shown { SW_SHOW } else { SW_HIDE };
            // SAFETY: takes the handle and a number by value. Its
            // messages are answered as in `put`.
            unsafe {
                ShowWindow(self.hwnd(), how);
            }
        }
    }
}

/// Runs `work`, on this thread, with `window` as large as its own program
/// takes it to be: a program that knows nothing of the scale of its screen
/// has another size for its window than the screen does, and paints it
/// at that.
pub(super) fn in_pixels_of<T>(window: isize, work: impl FnOnce() -> T) -> T {
    /// Puts back what the thread had, a panic in `work` too.
    struct Before(DPI_AWARENESS_CONTEXT);
    impl Drop for Before {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: takes by value what the thread had before.
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }
    // SAFETY: the first call takes any value for a handle and gives null
    // for one that is no window, with which the second changes nothing and
    // gives null too. It sets this thread alone.
    let _before = Before(unsafe {
        SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window as HWND))
    });
    work()
}

fn place_of(rect: RECT) -> Place {
    Place {
        x: rect.left,
        y: rect.top,
        w: rect.right - rect.left,
        h: rect.bottom - rect.top,
    }
}
