//! A calculation that can be stopped from another thread, and says there
//! how far it is.
//!
//! Whoever starts work that calculates makes a [`CalcRun`], keeps a copy,
//! and does the work inside [`CalcRun::watch`]. Every calculation of the
//! thread belongs to the run until that ends, wherever it is started from
//! (reading a file starts several), and those it hands to other threads
//! do too. The meter of a formula (`formula/eval/meter.rs`) and the loops
//! of a calculation (`book/calc.rs`) ask [`stopped`] often. What was not
//! worked out by then keeps what it shows and is put off (see
//! `book/put_off.rs`).

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Calculations that end when they are told to. Copies are of one run.
#[derive(Debug, Clone, Default)]
pub struct CalcRun(Arc<Run>);

#[derive(Debug, Default)]
struct Run {
    stopped: AtomicBool,
    /// When it ends by itself.
    until: Option<Instant>,
    /// Formulas to work out, as far as is known, and those worked out.
    all: AtomicU64,
    done: AtomicU64,
    /// Ends the run when it has been asked so many times whether it ended.
    #[cfg(test)]
    asks: Option<AtomicU64>,
}

thread_local! {
    static RUN: RefCell<Option<CalcRun>> = const { RefCell::new(None) };
    /// How often this thread asked whether a run's time has passed.
    static LOOKS: Cell<u32> = const { Cell::new(0) };
}

/// The clock is read once in so many asks: short formulas ask at every one,
/// and reading it takes as long as some of them.
const LOOK_AT_CLOCK: u32 = 16;

impl CalcRun {
    pub fn new() -> Self {
        Self::default()
    }

    /// A run that ends by itself once `time` has passed.
    pub fn lasting(time: Duration) -> Self {
        Self(Arc::new(Run {
            stopped: AtomicBool::new(time.is_zero()),
            until: Some(Instant::now() + time),
            ..Run::default()
        }))
    }

    /// A run that is stopped the `asks`th time a calculation asks.
    #[cfg(test)]
    pub(crate) fn asked(asks: u64) -> Self {
        Self(Arc::new(Run {
            asks: Some(AtomicU64::new(asks)),
            ..Run::default()
        }))
    }

    /// Ends its calculations within some milliseconds.
    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::Relaxed);
    }

    /// Whether it was stopped, or its time has passed.
    pub fn is_stopped(&self) -> bool {
        let run = &*self.0;
        #[cfg(test)]
        if let Some(asks) = &run.asks {
            let left = asks.load(Ordering::Relaxed);
            asks.store(left.saturating_sub(1), Ordering::Relaxed);
            if left <= 1 {
                self.stop();
            }
        }
        if run.stopped.load(Ordering::Relaxed) {
            return true;
        }
        let Some(until) = run.until else {
            return false;
        };
        let looks = LOOKS.replace(LOOKS.get().wrapping_add(1));
        let over = looks.is_multiple_of(LOOK_AT_CLOCK) && Instant::now() >= until;
        if over {
            self.stop();
        }
        over
    }

    /// How far it is, of 100, once it has begun to calculate. It may go
    /// back when a calculation finds more to do or the next one begins.
    pub fn percent(&self) -> Option<u8> {
        let all = self.0.all.load(Ordering::Relaxed);
        let done = self.0.done.load(Ordering::Relaxed).min(all);
        (all > 0).then(|| ((done as f64 / all as f64 * 100.) as u8).min(99))
    }

    /// Does `work`, whose calculations on this thread are this run's.
    pub fn watch<T>(&self, work: impl FnOnce() -> T) -> T {
        within(Some(self.clone()), work)
    }

    /// The run this thread works for, for a thread it has work done by.
    pub fn current() -> Option<Self> {
        current()
    }

    /// Whether somebody may be shown how far it is.
    fn is_counted(&self) -> bool {
        self.0.until.is_none()
    }
}

/// Does `work` on this thread as part of `run`.
pub(crate) fn within<T>(run: Option<CalcRun>, work: impl FnOnce() -> T) -> T {
    /// Puts back the run there was, however the work ends.
    struct Back(Option<CalcRun>);
    impl Drop for Back {
        fn drop(&mut self) {
            RUN.set(self.0.take());
        }
    }
    let _back = Back(RUN.replace(run));
    work()
}

/// The run this thread works for.
pub(crate) fn current() -> Option<CalcRun> {
    RUN.with_borrow(Clone::clone)
}

/// Whether this thread works for a run, which may be stopped.
pub(crate) fn is_watched() -> bool {
    RUN.with_borrow(Option::is_some)
}

/// Whether what this thread calculates should end.
pub(crate) fn stopped() -> bool {
    RUN.with_borrow(|run| run.as_ref().is_some_and(CalcRun::is_stopped))
}

/// Counts what `more` says among the formulas to work out. It is asked
/// only when somebody may look.
pub(crate) fn expect(more: impl FnOnce() -> usize) {
    if let Some(run) = current().filter(CalcRun::is_counted) {
        run.0.all.fetch_add(more() as u64, Ordering::Relaxed);
    }
}

/// Counts a formula worked out.
pub(crate) fn did_one() {
    RUN.with_borrow(|run| {
        if let Some(run) = run.as_ref().filter(|run| run.is_counted()) {
            run.0.done.fetch_add(1, Ordering::Relaxed);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_ends_when_told_or_when_its_time_has_passed() {
        let run = CalcRun::new();
        assert!(!run.watch(stopped));
        run.clone().stop();
        assert!(run.watch(stopped));
        assert!(!stopped());
        assert!(CalcRun::lasting(Duration::ZERO).watch(stopped));
        assert!(!CalcRun::lasting(Duration::from_secs(1000)).watch(stopped));
        let short = CalcRun::lasting(Duration::from_millis(1));
        std::thread::sleep(Duration::from_millis(2));
        assert!(short.watch(|| (0..LOOK_AT_CLOCK).any(|_| stopped())));
        let run = CalcRun::asked(3);
        assert_eq!(
            run.watch(|| [stopped(), stopped(), stopped()]),
            [false, false, true]
        );
    }

    #[test]
    fn a_run_says_how_far_it_is() {
        let run = CalcRun::new();
        assert_eq!(run.percent(), None);
        run.watch(|| {
            expect(|| 4);
            did_one();
        });
        assert_eq!(run.percent(), Some(25));
        run.watch(|| (0..5).for_each(|_| did_one()));
        assert_eq!(run.percent(), Some(99));
        // Nobody looks at one that lasts a moment.
        CalcRun::lasting(Duration::ZERO).watch(|| expect(|| unreachable!()));
    }
}
