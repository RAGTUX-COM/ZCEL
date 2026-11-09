//! Frame timing for performance work: with `ZCEL_FRAME_STATS=1` the
//! window scrolls down a row on every frame and prints, every so many
//! frames, how long building the grid took and how far apart the frames
//! were. A frame that misses the display's refresh shows up as an
//! interval of two refreshes or more.

use std::time::{Duration, Instant};

/// Frames per printed line.
const REPORT_EVERY: u32 = 120;

#[derive(Debug, Default)]
pub(super) struct FrameStats {
    last: Option<Instant>,
    frames: u32,
    build: Duration,
    longest_build: Duration,
    interval: Duration,
    longest_interval: Duration,
}

/// Whether frame timing was asked for.
pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ZCEL_FRAME_STATS").is_some_and(|v| v == "1"))
}

impl FrameStats {
    /// Notes a frame whose grid took `build` to put together.
    pub(super) fn frame(&mut self, build: Duration) {
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            let interval = now - last;
            self.interval += interval;
            self.longest_interval = self.longest_interval.max(interval);
        }
        self.frames += 1;
        self.build += build;
        self.longest_build = self.longest_build.max(build);
        if self.frames == REPORT_EVERY {
            eprintln!(
                "frames: grid built in {:.2?} (longest {:.2?}), {:.2?} apart (longest {:.2?})",
                self.build / REPORT_EVERY,
                self.longest_build,
                self.interval / REPORT_EVERY,
                self.longest_interval,
            );
            *self = Self {
                last: self.last,
                ..Self::default()
            };
        }
    }
}
