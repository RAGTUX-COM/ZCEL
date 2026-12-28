//! What working out a formula may cost. A line of text can ask for any
//! amount of work (names that double one another, LAMBDAs that call
//! themselves twice, arrays inside arrays), so every step taken, every
//! value put into an array and every cell read is counted, and a formula
//! that takes more than its room gives `#NUM!`. The count is the same on
//! every machine and every day, where a clock's would not be.
//!
//! The count is kept beside the thread rather than in [`super::Eval`],
//! since arrays are made and dropped where no `Eval` is at hand, and so
//! that a formula evaluated inside another shares its room.

use std::cell::Cell;

use crate::calc_run;

/// The most a formula may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Room {
    /// Units of work, each about a nanosecond: a few for a cell read, for
    /// a value of an array and for each part of a formula.
    pub steps: u64,
    /// Bytes held at once by arrays and the text in them.
    pub bytes: u64,
}

impl Room {
    /// The bytes any one formula may hold.
    pub const BYTES: u64 = 1 << 30;
}

/// For what is evaluated by itself, outside a recalculation: a step of
/// Evaluate Formula, a condition of a validation rule.
impl Default for Room {
    fn default() -> Self {
        Self {
            steps: 1 << 32,
            bytes: Self::BYTES,
        }
    }
}

/// What a formula took of its room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spent {
    pub steps: u64,
    /// It wanted more than there was, of either.
    pub out: bool,
}

impl Spent {
    /// Whether it had the steps it wanted but not the memory.
    pub fn is_out_of_memory(self, room: Room) -> bool {
        self.out && self.steps < room.steps
    }
}

/// The stack of the threads formulas are worked out on, in bytes. It is
/// address space until it is used.
pub(crate) const STACK: usize = 128 << 20;

/// How much of it a formula may take. LAMBDAs that call themselves, names
/// and brackets each have a limit, but not what they make together.
const MOST_STACK: usize = 112 << 20;

/// How much of the stack a formula may take on a thread that may have
/// little, as those an application has for work in the background do. One
/// that wants more is worked out again on a thread with [`STACK`].
const LITTLE_STACK: usize = 256 << 10;

/// Steps for each part of a formula worked out.
const PART: u64 = 32;

/// The steps after which a formula of a calculation that can be stopped
/// asks whether it was: about a millisecond's.
const SLICE: u64 = 1 << 19;

fn slice() -> u64 {
    #[cfg(test)]
    if let Some(steps) = tests::SLICE.get() {
        return steps;
    }
    SLICE
}

struct Meter {
    open: Cell<bool>,
    /// Steps to take before the next look at whether to stop.
    left: Cell<u64>,
    /// Those after them.
    rest: Cell<u64>,
    held: Cell<u64>,
    most_held: Cell<u64>,
    out: Cell<bool>,
    /// Where the stack was when the formula was begun.
    stack: Cell<usize>,
    /// How much of it the formula may take.
    most_stack: Cell<usize>,
    /// It wanted more.
    deep: Cell<bool>,
}

thread_local! {
    static METER: Meter = const {
        Meter {
            open: Cell::new(false),
            left: Cell::new(u64::MAX),
            rest: Cell::new(0),
            held: Cell::new(0),
            most_held: Cell::new(u64::MAX),
            out: Cell::new(false),
            stack: Cell::new(0),
            most_stack: Cell::new(LITTLE_STACK),
            deep: Cell::new(false),
        }
    };
}

/// About where on the stack the caller is.
#[inline(always)]
fn stack_here() -> usize {
    let here = 0u8;
    std::ptr::from_ref(std::hint::black_box(&here)).addr()
}

/// Runs `thread` as one that has [`STACK`], all of which formulas on it
/// may use.
pub(crate) fn with_stack<T>(thread: impl FnOnce() -> T) -> T {
    METER.with(|m| m.most_stack.set(MOST_STACK));
    thread()
}

/// Runs `work` within `room`, and says what it took: once more, on a
/// thread with more stack, if it needs that. Inside another such run it
/// shares that one's room and stack.
pub(crate) fn within<T: Send>(room: Room, work: impl Fn() -> T + Sync) -> (T, Spent) {
    let (done, spent, deep) = run(room, &work);
    if !deep || METER.with(|m| m.open.get() || m.most_stack.get() == MOST_STACK) {
        return (done, spent);
    }
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(STACK);
        let of = calc_run::current();
        let again = || calc_run::within(of, || with_stack(|| run(room, &work)));
        let again = thread.spawn_scoped(scope, again);
        // Without a thread to be had it stays the error it is.
        let Ok(again) = again else {
            return (done, spent);
        };
        match again.join() {
            Ok((done, spent, _)) => (done, spent),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// [`within`] for a formula that is worked out by itself, as that of a rule
/// for entries is: a run that stops calculations does not stop it, since
/// nobody would go on with it. Inside a formula it is part of that.
pub(crate) fn alone<T: Send>(room: Room, work: impl Fn() -> T + Sync) -> (T, Spent) {
    match METER.with(|m| m.open.get()) {
        true => within(room, work),
        false => calc_run::within(None, || within(room, work)),
    }
}

/// Runs `work` for [`within`], and says as well whether it wanted more of
/// the stack than it may have.
fn run<T>(room: Room, work: &impl Fn() -> T) -> (T, Spent, bool) {
    /// Closes the meter however `work` ends.
    struct Close;
    impl Drop for Close {
        fn drop(&mut self) {
            METER.with(|m| {
                m.open.set(false);
                m.out.set(false);
                m.left.set(u64::MAX);
                m.rest.set(0);
                m.most_held.set(u64::MAX);
            });
        }
    }
    let nested = METER.with(|m| m.open.get());
    if nested {
        let before = steps_left();
        let done = work();
        let (left, out) = (steps_left(), is_out());
        let steps = before - left;
        return (done, Spent { steps, out }, false);
    }
    METER.with(|m| {
        m.open.set(true);
        let now = match calc_run::is_watched() {
            true => room.steps.min(slice()),
            false => room.steps,
        };
        m.left.set(now);
        m.rest.set(room.steps - now);
        m.held.set(0);
        m.most_held.set(room.bytes);
        m.out.set(false);
        m.stack.set(stack_here());
        m.deep.set(false);
    });
    let close = Close;
    let done = work();
    let spent = METER.with(|m| Spent {
        steps: room.steps - (m.left.get() + m.rest.get()),
        out: m.out.get(),
    });
    drop(close);
    (done, spent, METER.with(|m| m.deep.get()))
}

fn take(m: &Meter, steps: u64) -> bool {
    match m.left.get().checked_sub(steps) {
        Some(left) => m.left.set(left),
        None => take_more(m, steps),
    }
    !m.out.get()
}

/// Takes `steps` where that is more than are left of a slice.
#[cold]
fn take_more(m: &Meter, steps: u64) {
    let rest = m.rest.get();
    let left = (m.left.get() + rest).checked_sub(steps);
    if left.is_none() || calc_run::stopped() {
        m.out.set(m.open.get());
    }
    let left = left.unwrap_or(0);
    let now = match rest {
        0 => left,
        _ => left.min(slice()),
    };
    m.left.set(now);
    m.rest.set(left - now);
}

/// For work that was counted all at once and takes long: whether to go on
/// with it. When not, nothing it gives is used.
pub(super) fn goes_on() -> bool {
    METER.with(|m| {
        if m.open.get() && calc_run::stopped() {
            m.out.set(true);
        }
        !m.out.get()
    })
}

/// Counts `steps`; `false` when the formula's room is used up, and
/// whatever it is doing should end.
pub(crate) fn spend(steps: u64) -> bool {
    METER.with(|m| take(m, steps))
}

/// Counts one part of a formula being worked out inside others; `false`
/// when it is one too many, or too deep.
pub(super) fn part() -> bool {
    METER.with(|m| {
        let deep = m.stack.get().abs_diff(stack_here()) > m.most_stack.get();
        if deep && m.open.get() {
            m.deep.set(true);
            // Nothing it gives from here on is used, or the error is.
            m.out.set(m.most_stack.get() < MOST_STACK);
            return false;
        }
        take(m, PART)
    })
}

/// The steps the formula has left.
pub(super) fn steps_left() -> u64 {
    METER.with(|m| m.left.get() + m.rest.get())
}

/// Whether the formula's room is used up.
pub(crate) fn is_out() -> bool {
    METER.with(|m| m.out.get())
}

/// Whether `steps` more could be taken, which are then counted as they
/// are. When not, the formula ends.
pub(super) fn affords(steps: u64) -> bool {
    METER.with(|m| m.left.get() >= steps || steps_left() >= steps || take(m, steps))
}

/// Whether `bytes` more may be held at once. When not, the formula ends.
pub(super) fn holds(bytes: u64) -> bool {
    METER.with(|m| {
        if m.held.get().saturating_add(bytes) > m.most_held.get() {
            m.out.set(m.open.get());
        }
        !m.out.get()
    })
}

/// Bytes an array holds, counted while it is there.
#[derive(Debug)]
pub(super) struct Held(u64);

impl Held {
    pub fn new(bytes: u64) -> Self {
        holds(bytes);
        METER.with(|m| m.held.set(m.held.get().saturating_add(bytes)));
        Self(bytes)
    }

    pub fn add(&mut self, bytes: u64) {
        holds(bytes);
        METER.with(|m| m.held.set(m.held.get().saturating_add(bytes)));
        self.0 += bytes;
    }
}

impl Clone for Held {
    fn clone(&self) -> Self {
        Self::new(self.0)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        METER.with(|m| m.held.set(m.held.get().saturating_sub(self.0)));
    }
}

/// How much an array holds is no part of what it is.
impl PartialEq for Held {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    thread_local! {
        /// In place of the usual slice, for formulas of this test thread.
        pub(crate) static SLICE: Cell<Option<u64>> = const { Cell::new(None) };
    }

    #[test]
    fn a_formula_that_may_be_stopped_has_the_room_of_any_other() {
        let room = Room {
            steps: 10_000,
            ..Room::default()
        };
        let work = |each: u64| move || (0..100).take_while(|_| spend(each)).count();
        SLICE.set(Some(64));
        for each in [0, 1, 7, 64, 99, 100, 101, 5000, 20_000] {
            let alone = within(room, work(each));
            let watched = calc_run::CalcRun::new().watch(|| within(room, work(each)));
            assert_eq!(alone, watched, "{each}");
        }
        let run = calc_run::CalcRun::asked(3);
        let (count, spent) = run.watch(|| within(room, work(10)));
        SLICE.set(None);
        assert!(spent.out);
        assert_eq!(count, 20);
    }
}
