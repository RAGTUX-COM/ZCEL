//! How much of the ribbon shows: the modes of Excel's Ribbon Display
//! Options, and the band shown for a moment over the grid when only the
//! tabs, or nothing, stays in the window.

/// A mode of Ribbon Display Options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The tabs and the band of commands, always.
    #[default]
    Always,
    /// The tabs; a tab pressed shows the band over the grid until a
    /// command runs.
    TabsOnly,
    /// Nothing but a line at the window's top edge, the window covering
    /// the screen; the line shows the tabs and the band over the grid.
    FullScreen,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Always, Mode::TabsOnly, Mode::FullScreen];

    /// Its name in the settings file.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::TabsOnly => "tabs-only",
            Self::FullScreen => "full-screen",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.tag() == tag)
    }

    /// Its name in the Ribbon Display Options menu, as Excel's.
    pub fn label(self) -> &'static str {
        match self {
            Self::Always => "Always show Ribbon",
            Self::TabsOnly => "Show tabs only",
            Self::FullScreen => "Full-screen mode",
        }
    }
}

/// The ribbon's display in one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Display {
    mode: Mode,
    /// The band is shown over the grid for now.
    open: bool,
}

impl Display {
    pub fn new(mode: Mode) -> Self {
        Self { mode, open: false }
    }

    pub fn mode(self) -> Mode {
        self.mode
    }

    /// Chooses `mode` from Ribbon Display Options.
    pub fn set(&mut self, mode: Mode) {
        self.mode = mode;
        self.open = false;
    }

    /// Ctrl+F1, or a double-click on a tab: collapses the ribbon to its
    /// tabs, or brings the band back.
    pub fn toggle(&mut self) {
        self.set(match self.mode {
            Mode::Always => Mode::TabsOnly,
            Mode::TabsOnly | Mode::FullScreen => Mode::Always,
        });
    }

    /// A tab was chosen, or the line at the window's edge pressed: the
    /// band shows over the grid where it is not in the window. Whether
    /// that changed anything.
    pub fn show(&mut self) -> bool {
        let opens = self.mode != Mode::Always && !self.open;
        self.open |= opens;
        opens
    }

    /// A command ran, Escape was pressed or the pointer pressed outside:
    /// the band over the grid goes. Whether there was one.
    pub fn dismiss(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }

    /// The tabs take room in the window.
    pub fn tabs_in_window(self) -> bool {
        self.mode != Mode::FullScreen
    }

    /// The band takes room in the window.
    pub fn band_in_window(self) -> bool {
        self.mode == Mode::Always
    }

    /// The band is drawn over the grid.
    pub fn band_over_grid(self) -> bool {
        self.open && self.mode != Mode::Always
    }

    /// The tabs are drawn over the grid too.
    pub fn tabs_over_grid(self) -> bool {
        self.open && self.mode == Mode::FullScreen
    }

    /// The band can be seen, in the window or over the grid.
    pub fn band_shown(self) -> bool {
        self.band_in_window() || self.band_over_grid()
    }

    /// The height the ribbon takes of the window, given those of the tab
    /// strip, the band, and the line full-screen mode leaves.
    pub fn height(self, tabs: f32, band: f32, edge: f32) -> f32 {
        match self.mode {
            Mode::Always => tabs + band,
            Mode::TabsOnly => tabs,
            Mode::FullScreen => edge,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_f1_collapses_to_the_tabs_and_back() {
        let mut d = Display::default();
        assert!(d.tabs_in_window() && d.band_in_window());
        assert_eq!(d.height(30., 100., 4.), 130.);
        d.toggle();
        assert_eq!(d.mode(), Mode::TabsOnly);
        assert!(d.tabs_in_window() && !d.band_in_window() && !d.band_shown());
        assert_eq!(d.height(30., 100., 4.), 30.);
        d.toggle();
        assert_eq!(d.mode(), Mode::Always);
    }

    #[test]
    fn a_tab_shows_the_band_over_the_grid_until_a_command_runs() {
        let mut d = Display::new(Mode::TabsOnly);
        assert!(d.show());
        assert!(d.band_over_grid() && d.band_shown() && !d.tabs_over_grid());
        // The window's share does not change: the grid stays put.
        assert_eq!(d.height(30., 100., 4.), 30.);
        assert!(!d.show(), "already shown");
        assert!(d.dismiss());
        assert!(!d.band_shown());
        assert!(!d.dismiss());
        // With the band always there, nothing shows over the grid.
        let mut d = Display::default();
        assert!(!d.show());
        assert!(!d.band_over_grid());
    }

    #[test]
    fn full_screen_leaves_a_line_that_shows_tabs_and_band() {
        let mut d = Display::new(Mode::FullScreen);
        assert!(!d.tabs_in_window() && !d.band_in_window());
        assert_eq!(d.height(30., 100., 4.), 4.);
        assert!(d.show());
        assert!(d.tabs_over_grid() && d.band_over_grid());
        // Ctrl+F1 leaves full-screen mode for the whole ribbon.
        d.toggle();
        assert_eq!(d.mode(), Mode::Always);
        assert!(!d.band_over_grid());
    }

    #[test]
    fn choosing_a_mode_closes_what_was_over_the_grid() {
        let mut d = Display::new(Mode::TabsOnly);
        d.show();
        d.set(Mode::FullScreen);
        assert!(!d.band_shown());
    }

    #[test]
    fn modes_round_trip_through_their_tags() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_tag(mode.tag()), Some(mode));
        }
        assert_eq!(Mode::from_tag("single-line"), None);
    }
}
