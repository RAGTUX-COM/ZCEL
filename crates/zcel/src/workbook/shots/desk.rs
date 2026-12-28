//! What keeps a picture of zcel from the person at the machine: which
//! desktop this process is on, and a job that takes from it what it could
//! still reach from another one.
//!
//! A Windows desktop keeps windows, focus and keys apart, but not the
//! clipboard, which all desktops of a session share, nor what a program
//! starts. [`confine`] closes both. The process gives up its right to the
//! clipboard of its window station, so that it cannot even open it: a job
//! alone forbids reading and writing, but lets a program empty it, which
//! GPUI does before it writes. And a job keeps it from other desktops and
//! from starting a program (a browser for a link, the PowerShell that
//! prints).
// The Win32 calls have no safe wrapper in the standard library, in
// `windows-sys` or in the `windows` crate.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::mem::size_of;

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HANDLE, HWND, RECT};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
    JOB_OBJECT_UILIMIT_WRITECLIPBOARD, JOBOBJECT_BASIC_LIMIT_INFORMATION,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECTINFOCLASS, JobObjectBasicLimitInformation,
    JobObjectBasicUIRestrictions, SetInformationJobObject,
};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop,
    OpenWindowStationW, SetProcessWindowStation, UOI_NAME,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, SendMessageW, WINSTA_ACCESSCLIPBOARD, WINSTA_ALL_ACCESS, WM_DPICHANGED,
    WM_GETOBJECT,
};

/// How `tools/excel_equation/rundesk.ps1` begins the names of the desktops
/// it makes. Windows' own are `Default` (the person's), `Winlogon` and
/// `Screen-saver`.
const PRIVATE: &str = "zcelgal";

/// The name of a desktop.
fn name_of(desktop: *mut c_void) -> Option<String> {
    if desktop.is_null() {
        return None;
    }
    let mut name = [0_u16; 256];
    let mut needed = 0;
    // SAFETY: writes at most the given number of bytes to `name`, a local
    // that outlives the call, and how many there are to `needed`. It fails
    // for a handle that is not a desktop's.
    let read = unsafe {
        GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            size_of::<[u16; 256]>() as u32,
            &mut needed,
        )
    };
    let end = name.iter().position(|unit| *unit == 0)?;
    (read != 0).then(|| String::from_utf16_lossy(&name[..end]))
}

/// The desktop the windows of this thread stand on.
fn own() -> Option<String> {
    // SAFETY: both take and give values only. The handle stays the
    // system's and is not to be closed.
    name_of(unsafe { GetThreadDesktop(GetCurrentThreadId()) })
}

/// The desktop on the screen, with the keyboard and the mouse. `None` when
/// Windows does not tell, as while the screen is locked.
fn on_screen() -> Option<String> {
    /// `DESKTOP_READOBJECTS`, the least that lets the name be read.
    const READ: u32 = 1;
    // SAFETY: takes values only and gives a handle, or null.
    let desktop = unsafe { OpenInputDesktop(0, 0, READ) };
    let name = name_of(desktop);
    if !desktop.is_null() {
        // SAFETY: the handle opened above, closed once.
        unsafe { CloseDesktop(desktop) };
    }
    name
}

/// Why no window may be opened on the desktop `own` while `on_screen` is
/// the one on the screen; `None` when it may.
fn refusal(own: Option<&str>, on_screen: Option<&str>) -> Option<String> {
    let said = match own {
        None => "Windows does not say which desktop this is".to_owned(),
        Some(name) if !name.starts_with(PRIVATE) => {
            format!("this is the desktop \"{name}\", and not a private one")
        }
        Some(name) if on_screen.is_some_and(|seen| seen.eq_ignore_ascii_case(name)) => {
            format!("the desktop \"{name}\" is the one on the screen")
        }
        Some(_) => return None,
    };
    Some(format!(
        "{said}. This build of zcel only runs through tools/zcel_shots/shots.ps1"
    ))
}

/// Fails on every desktop but one that `rundesk.ps1` made and nobody sees.
pub(super) fn is_private() -> Result<(), String> {
    refusal(own().as_deref(), on_screen().as_deref()).map_or(Ok(()), Err)
}

/// Exchanges this process' window station, the one all desktops of the
/// session belong to, for the same without the right to its clipboard, and
/// sees that it can no longer be opened.
fn give_up_clipboard() -> Result<(), String> {
    const RIGHTS: u32 = (WINSTA_ALL_ACCESS & !WINSTA_ACCESSCLIPBOARD) as u32;
    let name: Vec<u16> = "WinSta0\0".encode_utf16().collect();
    // SAFETY: `name` ends in a zero and outlives the call. The handle is
    // kept open for the life of the process, as the process then uses it.
    // `OpenClipboard` changes nothing by itself and is taken back at once
    // where it should succeed.
    let is_open = unsafe {
        let station = OpenWindowStationW(name.as_ptr(), 0, RIGHTS);
        if station.is_null() || SetProcessWindowStation(station) == 0 {
            return Err(format!(
                "no window station without its clipboard: {}",
                std::io::Error::last_os_error()
            ));
        }
        let is_open = OpenClipboard(std::ptr::null_mut()) != 0;
        if is_open {
            CloseClipboard();
        }
        is_open
    };
    if is_open {
        return Err("the clipboard is still within reach".to_owned());
    }
    Ok(())
}

/// Takes the clipboard, the other desktops, the settings of the system and
/// the starting of programs from this process, for as long as it runs.
/// Before it has a window or another thread.
pub(super) fn confine() -> Result<(), String> {
    give_up_clipboard()?;
    fn set<T>(job: HANDLE, class: JOBOBJECTINFOCLASS, what: &T) -> bool {
        // SAFETY: reads `size_of::<T>()` bytes of `what`, which is borrowed
        // for the call; `class` is the one Windows documents for `T` at
        // both places this is called.
        unsafe {
            SetInformationJobObject(
                job,
                class,
                std::ptr::from_ref(what).cast(),
                size_of::<T>() as u32,
            ) != 0
        }
    }
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
            | JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS,
    };
    let alone = JOBOBJECT_BASIC_LIMIT_INFORMATION {
        LimitFlags: JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        ActiveProcessLimit: 1,
        ..JOBOBJECT_BASIC_LIMIT_INFORMATION::default()
    };
    // SAFETY: a job without a name or attributes; null is allowed for both.
    // The handle is kept open for the life of the process, which is that of
    // the job.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    let done = !job.is_null()
        && set(job, JobObjectBasicUIRestrictions, &ui)
        && set(job, JobObjectBasicLimitInformation, &alone)
        // SAFETY: the job made above and this process' own pseudo handle.
        && unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) } != 0;
    if done {
        return Ok(());
    }
    Err(format!(
        "this process could not be confined: {}",
        std::io::Error::last_os_error()
    ))
}

/// The system's handle of a window GPUI made, as a number.
pub(super) fn handle(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(raw) => Some(raw.hwnd.get()),
        _ => None,
    }
}

/// Tells the window that it has come to a screen of `percent` scale, with
/// the message Windows sends for that, so that zcel draws as it would there
/// whatever the screen of this machine has. The window ends a little
/// smaller, so that it is laid out anew in any case; it is given its size
/// after this.
///
/// Not while the application is being updated: the window answers at once.
pub(super) fn rescale(window: isize, percent: u32) {
    let hwnd = window as HWND;
    let dpi = (percent * 96 / 100) as usize;
    let mut place = RECT::default();
    // SAFETY: the first writes the bounds of the window to `place`, a local;
    // it fails for a handle that is no longer a window's, and then nothing
    // is sent. The message is one Windows sends itself, with the scale in
    // both words of the first parameter and in the second a rectangle that
    // the window only reads before it answers, while `place` is alive. The
    // window is of this thread and the application is not being updated.
    unsafe {
        if GetWindowRect(hwnd, &mut place) != 0 {
            place.right -= 40;
            place.bottom -= 40;
            let place = std::ptr::from_ref(&place) as isize;
            SendMessageW(hwnd, WM_DPICHANGED, dpi | (dpi << 16), place);
        }
    }
}

/// Asks the window for what it tells a screen reader, as one does, so that
/// zcel begins to tell it. Not while the application is being updated.
pub(super) fn listen(window: isize) {
    /// `UiaRootObjectId`
    const ROOT: isize = -25;
    // SAFETY: the message carries two numbers and no pointer, to a window
    // of this thread. What it answers is for UI Automation and is let go.
    unsafe { SendMessageW(window as HWND, WM_GETOBJECT, 0, ROOT) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_private_desktop_nobody_sees_is_taken() {
        let person = Some("Default");
        assert_eq!(refusal(Some("zcelgal4711"), person), None);
        // While the screen is locked Windows does not say what is on it.
        assert_eq!(refusal(Some("zcelgal4711"), None), None);
        for own in ["Default", "default", "Winlogon", "Screen-saver", "", "x"] {
            let why = refusal(Some(own), person).expect(own);
            assert!(why.contains("shots.ps1"), "{why}");
            assert!(refusal(Some(own), None).is_some(), "{own}");
        }
        assert!(refusal(None, person).is_some());
        // One that somebody has switched to is on the screen.
        assert!(refusal(Some("zcelgal4711"), Some("zcelgal4711")).is_some());
    }

    /// The tests run where the person works, or a runner's service does.
    #[test]
    fn the_desktop_of_the_tests_is_refused() {
        let own = own().expect("a desktop");
        if !own.starts_with(PRIVATE) {
            assert!(is_private().is_err(), "{own}");
        }
    }

    /// The process that is confined is this test again, started anew.
    #[test]
    fn a_confined_process_starts_no_program() {
        const AGAIN: &str = "ZCEL_TEST_CONFINED";
        if std::env::var_os(AGAIN).is_none() {
            let done = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "--test-threads=1"])
                .arg("workbook::shots::desk::tests::a_confined_process_starts_no_program")
                .env(AGAIN, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&done.stdout).into_owned();
            assert!(done.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let list = || {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--list", "no such test"])
                .output()
        };
        assert!(list().is_ok_and(|done| done.status.success()));
        confine().unwrap();
        assert!(list().is_err());
        assert!(give_up_clipboard().is_ok(), "stays out of reach");
    }
}
