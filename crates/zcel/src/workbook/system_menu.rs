//! What zcel asks of the window itself on Windows, where GPUI has no call
//! for it: the window's system menu (Restore, Move, Size, Minimize,
//! Maximize, Close) on a right click of the title bar zcel draws, and
//! restoring a maximized window.
//!
//! Windows shows the system menu itself for a right click on a caption it
//! knows, and it does not know zcel's: the window's client area covers
//! the caption, and the default handling of a context-menu request looks
//! at the window's own frame, not at what the hit test answers. GPUI's
//! `show_window_menu` does nothing on Windows. So zcel asks the window to
//! pop its system menu up at the pointer, with the message Windows itself
//! uses for that (`WM_POPUPSYSTEMMENU`, 0x313: long-standing, and not in
//! the headers). Alt+Space opens the same menu without any of this.
//!
//! GPUI's `zoom_window` maximizes on Windows and never restores, and a
//! click on the Restore button is carried out by the system through the
//! hit test; a screen reader's press on it is not. So zcel asks the
//! window for `SC_RESTORE`, as the system menu's Restore does.
//!
//! Both are messages posted to the window GPUI made, found by its own
//! handle: they run from the window's message loop once the click or the
//! press has been handled, and the default window procedure carries them
//! out. The module is built on Windows only.
// The Win32 calls have no safe wrapper in the standard library, in
// `windows-sys` or in the `windows` crate, and GPUI makes none of them.
#![allow(unsafe_code)]

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, PostMessageW, SC_RESTORE, WM_SYSCOMMAND,
};

/// Pops the system menu up at a screen position given in the message's
/// `lParam`.
const WM_POPUPSYSTEMMENU: u32 = 0x0313;

/// A screen position as a mouse message carries it: x in the low word, y
/// in the high one, each a signed 16-bit number (a monitor left of or
/// above the main one has negative positions).
fn position(x: i32, y: i32) -> isize {
    let word = |v: i32| u32::from(v as i16 as u16);
    ((word(y) << 16) | word(x)) as i32 as isize
}

/// The system's handle of `window`, which GPUI made and holds while the
/// window is open.
fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(raw) => Some(raw.hwnd.get() as HWND),
        _ => None,
    }
}

/// Queues `message` for `window`.
fn post(window: &Window, message: u32, wparam: usize, lparam: isize) {
    let Some(hwnd) = handle(window) else {
        return;
    };
    // SAFETY: `PostMessageW` takes the handle and both parameters by value
    // and follows no pointer of ours; it only queues the message. The
    // handle is the one GPUI created `window` with and keeps until the
    // window is destroyed, and `window` is borrowed here, on the thread
    // that owns it. Were the window gone all the same, the call would
    // fail with ERROR_INVALID_WINDOW_HANDLE and post nothing.
    unsafe {
        PostMessageW(hwnd, message, wparam, lparam);
    }
}

/// Opens the system menu of `window` at the pointer.
pub(super) fn show_at_pointer(window: &Window) {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: `GetCursorPos` writes the pointer's position to `at`, a
    // local that outlives the call, and touches nothing else. It fails
    // only without access to the desktop, and then nothing is asked.
    if unsafe { GetCursorPos(&mut at) } == 0 {
        return;
    }
    post(window, WM_POPUPSYSTEMMENU, 0, position(at.x, at.y));
}

/// Restores `window` from maximized to the size and place it had.
pub(super) fn restore(window: &Window) {
    post(window, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
}

#[cfg(test)]
mod tests {
    use super::position;

    #[test]
    fn a_screen_position_packs_as_mouse_messages_carry_it() {
        assert_eq!(position(0, 0), 0);
        assert_eq!(position(300, 40), (40 << 16) | 300);
        // Left of and above the main monitor.
        assert_eq!(position(-1, 5), (5 << 16) | 0xFFFF);
        assert_eq!(position(10, -2), ((0xFFFE_u32 << 16) | 10) as i32 as isize);
    }
}
