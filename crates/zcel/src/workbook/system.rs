//! What the system says about how the window should look and move:
//! whether a contrast theme is on, with its colours, and whether
//! animation is off. GPUI asks the system for neither, and `unsafe` is
//! denied here, so on Windows they are read from the current user's
//! registry through the safe `windows-registry` crate
//! (`docs/design.md` section 7 and 2.7):
//!
//! - a contrast theme is on when bit 0 (`HCF_HIGHCONTRASTON`) of the
//!   string `Flags` under `Control Panel\Accessibility\HighContrast` is
//!   set, and its colours are the "R G B" strings under
//!   `Control Panel\Colors`;
//! - animation is off when "Animation effects" is off in the system's
//!   settings: bit 33 of the bytes of `UserPreferencesMask` under
//!   `Control Panel\Desktop`, which is where `SPI_GETCLIENTAREAANIMATION`
//!   keeps it (the booleans of `SystemParametersInfo` from `0x1000` up
//!   are the bits of that value, two indices to a bit), or when every
//!   interface effect is off (bit 31, `SPI_GETUIEFFECTS`).
//!
//! Both are read at start and again when a window is activated or the
//! system's colours change (see [`follow_system`]): the registry gives no
//! safe way to be told of a change, and someone who changes the setting
//! does it in another window and comes back.
//!
//! On other systems nothing is read: no contrast theme, animation on.
//! `ZCEL_REDUCE_MOTION=1` (or `0`) in the environment overrides the
//! system's animation setting everywhere.

use std::sync::Mutex;

use gpui::{App, Context, Window};

use super::theme::SystemColors;

/// What was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    /// The contrast theme's colours, when one is on.
    pub contrast: Option<SystemColors>,
    /// Animation is off.
    pub reduce_motion: bool,
}

/// Where the values come from: the registry, or a test's table. The
/// registry is read on Windows alone; elsewhere what follows is built
/// for the tests only.
#[cfg(any(windows, test))]
pub trait Registry {
    /// A string value of `key` under the current user's hive.
    fn string(&self, key: &str, name: &str) -> Option<String>;
    /// The bytes of a value of `key`.
    fn bytes(&self, key: &str, name: &str) -> Option<Vec<u8>>;
}

#[cfg(any(windows, test))]
const HIGH_CONTRAST: &str = r"Control Panel\Accessibility\HighContrast";
#[cfg(any(windows, test))]
const COLORS: &str = r"Control Panel\Colors";
#[cfg(any(windows, test))]
const DESKTOP: &str = r"Control Panel\Desktop";

/// `HCF_HIGHCONTRASTON`.
#[cfg(any(windows, test))]
const HIGH_CONTRAST_ON: u32 = 1;
/// The bits of `UserPreferencesMask` for `SPI_GETUIEFFECTS` (0x103E) and
/// `SPI_GETCLIENTAREAANIMATION` (0x1042).
#[cfg(any(windows, test))]
const UI_EFFECTS_BIT: usize = (0x103E - 0x1000) / 2;
#[cfg(any(windows, test))]
const CLIENT_AREA_ANIMATION_BIT: usize = (0x1042 - 0x1000) / 2;

/// A colour written as three decimal numbers, "R G B".
#[cfg(any(windows, test))]
fn parse_rgb(text: &str) -> Option<u32> {
    let mut parts = text.split_whitespace().map(|p| p.parse::<u8>().ok());
    let (r, g, b) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() {
        return None;
    }
    Some(u32::from_be_bytes([r, g, b, 0xff]))
}

/// Whether bit `bit` of `bytes` (little-endian, bit 0 the low bit of the
/// first byte) is set.
#[cfg(any(windows, test))]
fn bit(bytes: &[u8], bit: usize) -> Option<bool> {
    bytes.get(bit / 8).map(|b| (b >> (bit % 8)) & 1 == 1)
}

/// The contrast theme's colours, when one is on. A colour that cannot be
/// read makes the whole set unreadable, and then none is used.
#[cfg(any(windows, test))]
fn read_contrast(reg: &impl Registry) -> Option<SystemColors> {
    let flags: u32 = reg.string(HIGH_CONTRAST, "Flags")?.trim().parse().ok()?;
    if flags & HIGH_CONTRAST_ON == 0 {
        return None;
    }
    let colour = |name: &str| reg.string(COLORS, name).as_deref().and_then(parse_rgb);
    Some(SystemColors {
        window: colour("Window")?,
        window_text: colour("WindowText")?,
        highlight: colour("Hilight")?,
        highlight_text: colour("HilightText")?,
        button_face: colour("ButtonFace")?,
        button_text: colour("ButtonText")?,
        gray_text: colour("GrayText")?,
        hotlight: colour("HotTrackingColor")?,
    })
}

/// Whether the system has animation off. Unreadable means on.
#[cfg(any(windows, test))]
fn read_reduce_motion(reg: &impl Registry) -> bool {
    let Some(mask) = reg.bytes(DESKTOP, "UserPreferencesMask") else {
        return false;
    };
    let off = |b| bit(&mask, b) == Some(false);
    off(CLIENT_AREA_ANIMATION_BIT) || off(UI_EFFECTS_BIT)
}

/// What `reg` says.
#[cfg(any(windows, test))]
pub fn read_from(reg: &impl Registry) -> Look {
    Look {
        contrast: read_contrast(reg),
        reduce_motion: read_reduce_motion(reg),
    }
}

/// The current user's registry.
#[cfg(windows)]
struct CurrentUser;

#[cfg(windows)]
impl Registry for CurrentUser {
    fn string(&self, key: &str, name: &str) -> Option<String> {
        windows_registry::CURRENT_USER
            .open(key)
            .ok()?
            .get_string(name)
            .ok()
    }

    fn bytes(&self, key: &str, name: &str) -> Option<Vec<u8>> {
        let value = windows_registry::CURRENT_USER
            .open(key)
            .ok()?
            .get_value(name)
            .ok()?;
        Some(value.to_vec())
    }
}

/// What `ZCEL_REDUCE_MOTION` says, if it says `1` or `0`.
fn env_reduce_motion() -> Option<bool> {
    match std::env::var("ZCEL_REDUCE_MOTION").ok()?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// What the system says now.
fn read() -> Look {
    #[cfg(windows)]
    let mut look = read_from(&CurrentUser);
    #[cfg(not(windows))]
    let mut look = Look::default();
    if let Some(reduce) = env_reduce_motion() {
        look.reduce_motion = reduce;
    }
    look
}

/// The last thing read, `None` before the first read.
static LOOK: Mutex<Option<Look>> = Mutex::new(None);

/// What the system said when last asked; asked once at first use.
pub fn look() -> Look {
    let mut cached = LOOK.lock().unwrap_or_else(|e| e.into_inner());
    *cached.get_or_insert_with(read)
}

/// Asks the system again; whether the answer changed.
fn reread() -> bool {
    let now = read();
    let mut cached = LOOK.lock().unwrap_or_else(|e| e.into_inner());
    cached.replace(now) != Some(now)
}

/// Keeps the view `cx` builds in `window` drawing as the system says:
/// redrawn when the system's light or dark mode changes, and the system
/// asked again when the window is activated or the mode changes, every
/// window redrawn when the answer changed. Sets GPUI's reduced motion,
/// which its animations follow.
pub fn follow_system<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    cx.set_reduce_motion(look().reduce_motion);
    cx.observe_window_appearance(window, |_, _, cx| {
        changed(cx);
        cx.notify();
    })
    .detach();
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            changed(cx);
        }
    })
    .detach();
}

/// Asks the system again and, when the answer changed, puts it in force
/// in every window.
fn changed(cx: &mut App) {
    if reread() {
        cx.set_reduce_motion(look().reduce_motion);
        cx.refresh_windows();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// A registry made of a table.
    #[derive(Default)]
    struct Fake {
        strings: HashMap<(&'static str, &'static str), String>,
        bytes: HashMap<(&'static str, &'static str), Vec<u8>>,
    }

    impl Fake {
        fn with(mut self, key: &'static str, name: &'static str, value: &str) -> Self {
            self.strings.insert((key, name), value.to_owned());
            self
        }

        fn with_bytes(mut self, key: &'static str, name: &'static str, value: &[u8]) -> Self {
            self.bytes.insert((key, name), value.to_vec());
            self
        }

        /// The colours of a contrast theme as Windows writes them, from
        /// the lines of its `.theme` file's `[Control Panel\Colors]`.
        fn colours(self, lines: &str) -> Self {
            lines.lines().fold(self, |reg, line| {
                let (name, value) = line.trim().split_once('=').unwrap();
                let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
                reg.with(COLORS, name, value)
            })
        }
    }

    impl Registry for Fake {
        fn string(&self, key: &str, name: &str) -> Option<String> {
            self.strings
                .iter()
                .find(|((k, n), _)| *k == key && *n == name)
                .map(|(_, v)| v.clone())
        }

        fn bytes(&self, key: &str, name: &str) -> Option<Vec<u8>> {
            self.bytes
                .iter()
                .find(|((k, n), _)| *k == key && *n == name)
                .map(|(_, v)| v.clone())
        }
    }

    /// Night sky as `hc2.theme` gives it.
    const NIGHT_SKY: &str = "ButtonFace=0 0 0
        ButtonText=255 238 50
        GrayText=166 166 166
        Hilight=214 180 253
        HilightText=43 43 43
        HotTrackingColor=128 128 255
        Window=0 0 0
        WindowText=255 255 255";

    /// The values of the machine this was written on, with no contrast
    /// theme on.
    const NO_CONTRAST: &str = "ButtonFace=240 240 240
        ButtonText=0 0 0
        GrayText=109 109 109
        Hilight=0 120 212
        HilightText=255 255 255
        HotTrackingColor=0 102 204
        Window=255 255 255
        WindowText=0 0 0";

    /// `UserPreferencesMask` on that machine, animation on.
    const MASK: [u8; 8] = [0x9E, 0x1E, 0x07, 0x80, 0x12, 0x00, 0x00, 0x00];

    #[test]
    fn a_contrast_theme_is_read_when_its_flag_is_on() {
        let on = Fake::default()
            .with(HIGH_CONTRAST, "Flags", "127")
            .colours(NIGHT_SKY);
        assert_eq!(read_from(&on).contrast, Some(SystemColors::NIGHT_SKY));
        // `Flags` of 126 has every bit but the one that says it is on.
        let off = Fake::default()
            .with(HIGH_CONTRAST, "Flags", "126")
            .colours(NO_CONTRAST);
        assert_eq!(read_from(&off).contrast, None);
        assert_eq!(read_from(&Fake::default()).contrast, None);
    }

    #[test]
    fn a_colour_that_cannot_be_read_drops_the_set() {
        let broken = Fake::default()
            .with(HIGH_CONTRAST, "Flags", "1")
            .colours(NIGHT_SKY)
            .with(COLORS, "Hilight", "214 180");
        assert_eq!(read_from(&broken).contrast, None);
        let flags = Fake::default()
            .with(HIGH_CONTRAST, "Flags", "on")
            .colours(NIGHT_SKY);
        assert_eq!(read_from(&flags).contrast, None);
    }

    #[test]
    fn colours_are_three_numbers() {
        assert_eq!(parse_rgb("0 120 212"), Some(0x0078d4ff));
        assert_eq!(parse_rgb(" 255  255 255 "), Some(0xffffffff));
        assert_eq!(parse_rgb("256 0 0"), None);
        assert_eq!(parse_rgb("1 2"), None);
        assert_eq!(parse_rgb("1 2 3 4"), None);
    }

    #[test]
    fn animation_is_off_when_its_bit_is_clear() {
        let on = Fake::default().with_bytes(DESKTOP, "UserPreferencesMask", &MASK);
        assert!(!read_from(&on).reduce_motion);
        // "Animation effects" off clears bit 33: byte 4, 0x02.
        let mut mask = MASK;
        mask[4] &= !0x02;
        let off = Fake::default().with_bytes(DESKTOP, "UserPreferencesMask", &mask);
        assert!(read_from(&off).reduce_motion);
        // Every interface effect off clears bit 31: byte 3, 0x80.
        let mut mask = MASK;
        mask[3] &= !0x80;
        let off = Fake::default().with_bytes(DESKTOP, "UserPreferencesMask", &mask);
        assert!(read_from(&off).reduce_motion);
        // Nothing to read, or too short a value: animation stays on.
        assert!(!read_from(&Fake::default()).reduce_motion);
        let short = Fake::default().with_bytes(DESKTOP, "UserPreferencesMask", &MASK[..2]);
        assert!(!read_from(&short).reduce_motion);
        assert_eq!((UI_EFFECTS_BIT, CLIENT_AREA_ANIMATION_BIT), (31, 33));
    }

    /// The real registry answers without failing; what it says depends
    /// on the machine.
    #[cfg(windows)]
    #[test]
    fn the_registry_can_be_read() {
        let flags = CurrentUser.string(HIGH_CONTRAST, "Flags");
        assert!(flags.is_some_and(|f| f.trim().parse::<u32>().is_ok()));
        assert!(CurrentUser.bytes(DESKTOP, "UserPreferencesMask").is_some());
    }
}
