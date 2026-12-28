//! What Insert > Screenshot asks the system for: the titles of the open
//! windows, a picture of one of them, and a picture of the screen or of
//! the part the person marks. Nothing is asked for before the person has
//! chosen the command, and nothing taken is kept: a [`Shot`] lives in
//! memory until it is put on the sheet or let go.
//!
//! Windows lets a program list and take windows, so there zcel shows the
//! list and the screen to mark a part of ([`Windows`]). macOS and the
//! portals of Linux have a picker of their own that asks for the
//! permission too, so there the system does both ([`Picker`]).
//!
//! No test reaches the real screen: without a [`Screen`] of its own a
//! test has none ([`Screen::of`]).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use gpui::{App, Global};
use zcel_core::Picture;
use zcel_io::raster::Raster;

/// A picture taken, from the top left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shot {
    pub width: u32,
    pub height: u32,
    /// Red, green, blue and opacity of each pixel.
    pub rgba: Vec<u8>,
}

/// A part of a shot, in its pixels: left, top, right and bottom.
pub(super) type Part = [u32; 4];

impl Shot {
    /// The shot of `rgba`, with every pixel opaque: what the system says
    /// of the opacity of a window's pixels means nothing.
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    pub(super) fn opaque(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Self> {
        let size = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
        if size == 0 || rgba.len() != size {
            return None;
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Some(Self {
            width,
            height,
            rgba,
        })
    }

    /// The part of it in `part`, cut to what there is; `None` when that
    /// is nothing.
    pub(super) fn cropped(&self, [left, top, right, bottom]: Part) -> Option<Self> {
        let (right, bottom) = (right.min(self.width), bottom.min(self.height));
        if left >= right || top >= bottom {
            return None;
        }
        let line = self.width as usize * 4;
        let across = left as usize * 4..right as usize * 4;
        let rgba = self
            .rgba
            .chunks_exact(line)
            .take(bottom as usize)
            .skip(top as usize)
            .flat_map(|row| &row[across.clone()])
            .copied()
            .collect();
        Some(Self {
            width: right - left,
            height: bottom - top,
            rgba,
        })
    }

    /// The shot at a whole fraction of its size, the smallest that is
    /// still as large as `width` by `height`: each pixel is the mean of
    /// those it stands for.
    pub(super) fn shrunk(&self, width: u32, height: u32) -> Raster {
        let by = (self.width / width.max(1))
            .min(self.height / height.max(1))
            .max(1);
        let (w, h) = (self.width / by, self.height / by);
        let line = self.width as usize * 4;
        let step = by as usize;
        let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let mut sum = [0_u32; 4];
                for row in 0..step {
                    let at = (y * step + row) * line + x * step * 4;
                    for pixel in self.rgba[at..at + step * 4].as_chunks::<4>().0 {
                        for (sum, part) in sum.iter_mut().zip(pixel) {
                            *sum += u32::from(*part);
                        }
                    }
                }
                rgba.extend(sum.map(|s| (s / (by * by)) as u8));
            }
        }
        Raster {
            width: w,
            height: h,
            rect: [0., 0., f64::from(w), f64::from(h)],
            rgba,
        }
    }

    /// The shot as the picture a workbook keeps.
    pub(super) fn picture(self) -> Option<Picture> {
        let raster = Raster {
            rect: [0., 0., f64::from(self.width), f64::from(self.height)],
            width: self.width,
            height: self.height,
            rgba: self.rgba,
        };
        Picture::from_bytes(raster.png()?, Some("png"))
    }
}

/// Why there is no picture.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) enum Failure {
    /// The person called it off.
    Cancelled,
    /// The system does not let zcel, and what the person can do.
    Refused(&'static str),
    /// The window has closed, or was minimized, since the list was made.
    Gone,
    Other(String),
}

impl Failure {
    /// What the status bar says; nothing of what the person called off.
    pub(super) fn said(&self) -> Option<String> {
        match self {
            Self::Cancelled => None,
            Self::Refused(why) => Some((*why).to_owned()),
            Self::Gone => {
                Some("That window can no longer be captured: it was closed or minimized.".into())
            }
            Self::Other(why) => Some(format!("Couldn't take a screenshot: {why}")),
        }
    }
}

/// A window that can be captured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenWindow {
    pub id: isize,
    pub title: String,
}

/// A system that lets zcel list windows and take them.
pub(super) trait Windows: Send + Sync {
    /// The windows that show something, the front one first, without
    /// `own`. Only their titles are read.
    fn list(&self, own: Option<isize>) -> Vec<OpenWindow>;
    fn window(&self, id: isize) -> Result<Shot, Failure>;
    /// All screens as they stand to each other.
    fn screen(&self) -> Result<Shot, Failure>;
}

/// What a system's picker is to pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Window,
    Clipping,
}

pub(super) type Picked = Pin<Box<dyn Future<Output = Result<Picture, Failure>> + Send>>;

/// A system that asks the person itself what to take.
pub(super) trait Picker: Send + Sync {
    fn pick(&self, what: Pick) -> Picked;
}

/// How screenshots are taken here.
#[derive(Clone)]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) enum Screen {
    Lists(Arc<dyn Windows>),
    Picks(Arc<dyn Picker>),
}

impl Global for Screen {}

impl Screen {
    /// The system's screen; in a test, and in the build that pictures zcel
    /// (`shots.rs`), the one made for it or none.
    pub(super) fn of(cx: &App) -> Option<Self> {
        if let Some(made) = cx.try_global::<Self>() {
            return Some(made.clone());
        }
        if cfg!(any(test, feature = "shots")) {
            return None;
        }
        system()
    }
}

#[cfg(windows)]
fn system() -> Option<Screen> {
    Some(Screen::Lists(Arc::new(win::Desktop)))
}

#[cfg(target_os = "macos")]
fn system() -> Option<Screen> {
    Some(Screen::Picks(Arc::new(mac::ScreenCapture)))
}

#[cfg(target_os = "linux")]
fn system() -> Option<Screen> {
    Some(Screen::Picks(Arc::new(portal::Portal)))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn system() -> Option<Screen> {
    None
}

/// The part of a window's picture its frame covers: Windows counts the
/// borders it draws nothing in as the window's. Both are left, top,
/// right and bottom on the screen.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn seen_part(window: [i32; 4], frame: [i32; 4]) -> Part {
    let [left, top, right, bottom] = window;
    let far = |v: i32, from: i32| u32::try_from(v.saturating_sub(from)).unwrap_or(0);
    [
        far(frame[0].clamp(left, right.max(left)), left),
        far(frame[1].clamp(top, bottom.max(top)), top),
        far(frame[2].clamp(left, right.max(left)), left),
        far(frame[3].clamp(top, bottom.max(top)), top),
    ]
}

/// `part` of a window `size` pixels large, in the pixels of a shot of it
/// `shot` large. The two differ for a window Windows stretches: that of a
/// program that knows nothing of the scale of its screen, which paints
/// itself at the size it believes it has.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn in_shot(part: Part, size: [i32; 2], shot: [u32; 2]) -> Part {
    let to = |v: u32, i: usize| {
        let (size, shot) = (u64::from(size[i].max(1).unsigned_abs()), u64::from(shot[i]));
        u32::try_from((u64::from(v) * shot + size / 2) / size).unwrap_or(u32::MAX)
    };
    [
        to(part[0], 0),
        to(part[1], 1),
        to(part[2], 0),
        to(part[3], 1),
    ]
}

/// Whether `file` is where a portal puts a picture only to hand it over:
/// right in the system's folder for passing files, or in the person's
/// folder of the session. Anywhere else (GNOME keeps its screenshots in
/// the Pictures folder) it is the person's, and not zcel's to delete.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn is_for_passing(file: &str) -> bool {
    let Some((folder, name)) = file.rsplit_once('/') else {
        return false;
    };
    let is_session = |folder: &str| {
        folder
            .strip_prefix("/run/user/")
            .is_some_and(|user| !user.is_empty() && user.bytes().all(|b| b.is_ascii_digit()))
    };
    !name.is_empty() && (folder == "/tmp" || is_session(folder))
}

/// The file a `file:` address of this machine names, its `%` signs
/// undone.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn file_of(uri: &str) -> Option<String> {
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    if !path.starts_with('/') {
        return None;
    }
    let mut out = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            u8::try_from(digit()? * 16 + digit()?).ok()?
        } else {
            byte
        });
    }
    String::from_utf8(out).ok()
}

/// Windows: the windows by `winsafe`, their pixels by `win-screenshot`,
/// which asks each window to paint itself, so that what lies over it is
/// not in the picture.
#[cfg(windows)]
mod win {
    use winsafe::{DwmAttr, EnumWindows, HWND, RECT, co};

    use super::super::window_place::in_pixels_of;
    use super::{Failure, OpenWindow, Shot, Windows, in_shot, seen_part};

    pub(super) struct Desktop;

    fn id(window: &HWND) -> isize {
        window.ptr() as isize
    }

    /// Whether a window shows something a person would call a window:
    /// not one kept invisible by the system (an app put to sleep, another
    /// desktop's), a tool's, or the desktop itself.
    fn shows(window: &HWND) -> bool {
        if !window.IsWindowVisible() || window.IsIconic() {
            return false;
        }
        let cloaked = match window.DwmGetWindowAttribute(co::DWMWA::CLOAKED) {
            Ok(DwmAttr::Cloaked(by)) => by.raw() != 0,
            _ => false,
        };
        let styles = window.GetWindowLongPtr(co::GWLP::EXSTYLE) as u32;
        let is_tool = styles & co::WS_EX::TOOLWINDOW.raw() != 0;
        !cloaked && !is_tool && window.GetClassName().is_ok_and(|class| class != "Progman")
    }

    fn sides(rect: RECT) -> [i32; 4] {
        [rect.left, rect.top, rect.right, rect.bottom]
    }

    impl Windows for Desktop {
        fn list(&self, own: Option<isize>) -> Vec<OpenWindow> {
            let mut found = Vec::new();
            let _ = EnumWindows(|window: HWND| {
                if Some(id(&window)) != own
                    && shows(&window)
                    && let Ok(title) = window.GetWindowText()
                    && !title.trim().is_empty()
                {
                    found.push(OpenWindow {
                        id: id(&window),
                        title,
                    });
                }
                true
            });
            found
        }

        fn window(&self, wanted: isize) -> Result<Shot, Failure> {
            let mut found = None;
            let _ = EnumWindows(|window: HWND| {
                if id(&window) == wanted && shows(&window) {
                    found = Some(window);
                }
                true
            });
            let window = found.ok_or(Failure::Gone)?;
            let whole = window.GetWindowRect().map_err(|_| Failure::Gone)?;
            let frame = match window.DwmGetWindowAttribute(co::DWMWA::EXTENDED_FRAME_BOUNDS) {
                Ok(DwmAttr::ExtendedFrameBounds(rect)) => sides(rect),
                _ => sides(whole),
            };
            let take = || win_screenshot::capture::capture_window(wanted);
            let taken =
                in_pixels_of(wanted, take).map_err(|e| Failure::Other(e.message().to_string()))?;
            let shot = Shot::opaque(taken.width, taken.height, taken.pixels);
            let shot = shot.ok_or(Failure::Gone)?;
            let size = [whole.right - whole.left, whole.bottom - whole.top];
            let part = seen_part(sides(whole), frame);
            let part = in_shot(part, size, [shot.width, shot.height]);
            Ok(shot.cropped(part).unwrap_or(shot))
        }

        fn screen(&self) -> Result<Shot, Failure> {
            let nothing = || Failure::Other("Windows gave no picture of the screen".to_owned());
            let taken = win_screenshot::capture::capture_display().map_err(|_| nothing())?;
            Shot::opaque(taken.width, taken.height, taken.pixels).ok_or_else(nothing)
        }
    }
}

/// macOS: the system's `screencapture`, which has the person point at a
/// window or drag round a part of the screen, and for which macOS asks
/// for the permission to record the screen in zcel's name.
#[cfg(target_os = "macos")]
mod mac {
    use std::process::{Command, Stdio};

    use zcel_core::Picture;

    use super::{Failure, Pick, Picked, Picker};

    const REFUSED: &str = "macOS did not let zcel record the screen. Allow it in System \
        Settings > Privacy & Security > Screen & System Audio Recording, then start zcel again.";

    pub(super) struct ScreenCapture;

    fn take(what: Pick) -> Result<Picture, Failure> {
        let failed = |e: std::io::Error| Failure::Other(e.to_string());
        // The tool gives its picture in a file alone: one only this
        // person can read, gone when this returns.
        let folder = tempfile::tempdir().map_err(failed)?;
        let file = folder.path().join("screenshot.png");
        let done = Command::new("/usr/sbin/screencapture")
            .args(match what {
                Pick::Window => ["-i", "-w"],
                Pick::Clipping => ["-i", "-s"],
            })
            .args(["-o", "-x", "-t", "png"])
            .arg(&file)
            .stdin(Stdio::null())
            .output()
            .map_err(failed)?;
        match std::fs::read(&file) {
            Ok(bytes) => Picture::from_bytes(bytes, Some("png"))
                .ok_or_else(|| Failure::Other("macOS gave no picture".to_owned())),
            // It says something when it could not, and nothing when the
            // person pressed Escape.
            Err(_) if done.stderr.trim_ascii().is_empty() => Err(Failure::Cancelled),
            Err(_) => Err(Failure::Refused(REFUSED)),
        }
    }

    impl Picker for ScreenCapture {
        fn pick(&self, what: Pick) -> Picked {
            Box::pin(async move { take(what) })
        }
    }
}

/// Linux: the desktop's portal, on Wayland and X11 alike, which shows its
/// own dialog and asks for the permission.
#[cfg(target_os = "linux")]
mod portal {
    use std::time::SystemTime;

    use ashpd::desktop::ResponseError;
    use ashpd::desktop::screenshot::{AvailableTargets, ScreenshotOptions, ScreenshotProxy};
    use zcel_core::Picture;

    use super::{Failure, Pick, Picked, Picker, file_of, is_for_passing};

    const REFUSED: &str = "The desktop did not give zcel a screenshot. If it was not allowed \
        before, allow it in the desktop's settings for apps.";
    const NONE: &str = "This desktop has no portal for screenshots (xdg-desktop-portal), which \
        zcel needs to take one.";

    pub(super) struct Portal;

    fn failure(e: ashpd::Error) -> Failure {
        match e {
            ashpd::Error::Response(ResponseError::Cancelled) => Failure::Cancelled,
            ashpd::Error::Response(ResponseError::Other) | ashpd::Error::NoResponse => {
                Failure::Refused(REFUSED)
            }
            ashpd::Error::PortalNotFound(_) => Failure::Refused(NONE),
            e => Failure::Other(e.to_string()),
        }
    }

    async fn take(what: Pick) -> Result<Picture, Failure> {
        let started = SystemTime::now();
        let target = match what {
            Pick::Window => AvailableTargets::Window,
            Pick::Clipping => AvailableTargets::Area,
        };
        // A portal too old to know targets passes over it, and its dialog
        // has the choice.
        let options = ScreenshotOptions::default()
            .set_interactive(true)
            .set_modal(true)
            .set_target(target);
        let proxy = ScreenshotProxy::new().await.map_err(failure)?;
        let request = proxy.screenshot(None, options).await.map_err(failure)?;
        let taken = request.response().map_err(failure)?;
        let nothing = || Failure::Other("the desktop gave no picture".to_owned());
        let file = file_of(taken.uri().as_str()).ok_or_else(nothing)?;
        let bytes = std::fs::read(&file).map_err(|e| Failure::Other(e.to_string()))?;
        // The portal leaves its picture in a file. One made only to be
        // handed over goes; one the desktop keeps for the person stays, and
        // so does a file older than the question.
        let is_new = std::fs::symlink_metadata(&file)
            .is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|at| at >= started));
        if is_new && is_for_passing(&file) {
            let _ = std::fs::remove_file(&file);
        }
        Picture::from_bytes(bytes, Some("png")).ok_or_else(nothing)
    }

    impl Picker for Portal {
        fn pick(&self, what: Pick) -> Picked {
            Box::pin(take(what))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up shot whose pixels say where they are.
    fn made(width: u32, height: u32) -> Shot {
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| [x as u8, y as u8, 7, 0]));
        Shot::opaque(width, height, pixels.flatten().collect()).unwrap()
    }

    #[test]
    fn a_part_is_cut_out_and_never_more_than_there_is() {
        let shot = made(6, 4);
        let part = shot.cropped([2, 1, 4, 3]).unwrap();
        assert_eq!((part.width, part.height), (2, 2));
        let expected = [
            [2, 1, 7, 255],
            [3, 1, 7, 255],
            [2, 2, 7, 255],
            [3, 2, 7, 255],
        ];
        assert_eq!(part.rgba, expected.concat());
        assert_eq!(shot.cropped([0, 0, 99, 99]), Some(shot.clone()));
        assert_eq!(shot.cropped([3, 1, 3, 2]), None);
        assert_eq!(shot.cropped([9, 0, 12, 2]), None);
    }

    #[test]
    fn a_shot_of_the_wrong_size_is_none() {
        assert_eq!(Shot::opaque(2, 2, vec![0; 15]), None);
        assert_eq!(Shot::opaque(0, 2, Vec::new()), None);
    }

    #[test]
    fn it_is_shown_small_by_the_mean_of_its_pixels() {
        let small = made(9, 4).shrunk(4, 2);
        assert_eq!((small.width, small.height), (4, 2));
        // Of the pixels 0 and 1 across, 0 and 1 down; then 2 and 3.
        assert_eq!(small.rgba[..8], [0, 0, 7, 255, 2, 0, 7, 255]);
        // One smaller than asked for stays as it is.
        let same = made(3, 2).shrunk(100, 100);
        assert_eq!((same.width, same.height), (3, 2));
    }

    #[test]
    fn it_becomes_a_picture_of_its_size() {
        let picture = made(6, 4).picture().unwrap();
        assert_eq!(picture.pixel_size(), Some((6, 4)));
    }

    #[test]
    fn the_borders_a_window_does_not_draw_are_left_out() {
        let window = [93, 50, 907, 657];
        assert_eq!(seen_part(window, [100, 50, 900, 650]), [7, 0, 807, 600]);
        assert_eq!(seen_part(window, window), [0, 0, 814, 607]);
        // Maximized, a window reaches over the screen's edges.
        let over = seen_part([-8, -8, 1928, 1048], [0, 0, 1920, 1040]);
        assert_eq!(over, [8, 8, 1928, 1048]);
        // A frame that makes no sense takes nothing outside.
        assert_eq!(seen_part([0, 0, 10, 10], [-5, 20, 40, 5]), [0, 10, 10, 5]);
    }

    #[test]
    fn a_window_that_is_stretched_is_cut_in_its_own_pixels() {
        // 400 by 300 to its program, on a screen at 175%.
        let part = seen_part([175, 210, 875, 735], [187, 210, 863, 723]);
        assert_eq!(part, [12, 0, 688, 513]);
        assert_eq!(in_shot(part, [700, 525], [400, 300]), [7, 0, 393, 293]);
        assert_eq!(in_shot(part, [700, 525], [700, 525]), part);
        assert_eq!(in_shot(part, [0, 0], [0, 0]), [0; 4]);
    }

    #[test]
    fn only_a_file_made_to_be_handed_over_is_deleted() {
        for file in ["/tmp/out.png", "/run/user/1000/Screenshot 1.png"] {
            assert!(is_for_passing(file), "{file}");
        }
        for file in [
            "/home/ada/Pictures/Screenshots/Screenshot from 2026-12-27.png",
            "/home/ada/.cache/shot.png",
            "/tmp/../home/ada/Pictures/a.png",
            "/tmp/kept/a.png",
            "/run/user/1000/doc/1a2b/a.png",
            "/run/user/../a.png",
            "/run/user//a.png",
            "/tmp/",
            "a.png",
        ] {
            assert!(!is_for_passing(file), "{file}");
        }
    }

    #[test]
    fn a_portals_address_names_its_file() {
        assert_eq!(
            file_of("file:///run/A%20shot%C3%A9.png").as_deref(),
            Some("/run/A shot\u{e9}.png")
        );
        assert_eq!(file_of("file://localhost/a.png").as_deref(), Some("/a.png"));
        for bad in [
            "https://a/b.png",
            "file://host/a.png",
            "file:///a%2",
            "file:///%zz",
        ] {
            assert_eq!(file_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn what_failed_is_said_but_not_what_was_called_off() {
        assert_eq!(Failure::Cancelled.said(), None);
        assert_eq!(Failure::Refused("No.").said().as_deref(), Some("No."));
        assert!(Failure::Gone.said().unwrap().contains("closed"));
    }
}
