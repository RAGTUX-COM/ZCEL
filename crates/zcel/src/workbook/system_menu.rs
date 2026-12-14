//! The window's system menu (Restore, Move, Size, Minimize, Maximize,
//! Close) on a right click of the title bar zcel draws on Windows.
//!
//! Windows shows that menu itself for a right click on a caption it
//! knows, and it does not know zcel's: the window's client area covers
//! the caption, and the default handling of a context-menu request looks
//! at the window's own frame, not at what the hit test answers. GPUI's
//! `show_window_menu` does nothing on Windows. So zcel asks the window to
//! pop its system menu up at the pointer, with the message Windows itself
//! uses for that (`WM_POPUPSYSTEMMENU`, 0x313: long-standing, and not in
//! the headers). The message is posted, so the menu opens from the
//! window's own message loop once the click has been handled, and the
//! default window procedure runs what is chosen. Alt+Space opens the same
//! menu without any of this.
// The Win32 calls have no safe wrapper in the standard library.
#![allow(unsafe_code)]

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, PostMessageW,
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

/// Opens the system menu of zcel's window in front, at the pointer. It
/// does nothing if the window in front is not this process's (the click
/// that asks for the menu has just made it so).
pub(super) fn show_at_pointer() {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: the calls take a window handle the system has just given
    // (checked for null, and for being this process's), and pointers to
    // locals that outlive them.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        if process != GetCurrentProcessId() || GetCursorPos(&mut at) == 0 {
            return;
        }
        PostMessageW(window, WM_POPUPSYSTEMMENU, 0, position(at.x, at.y));
    }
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
