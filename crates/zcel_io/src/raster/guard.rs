//! Work done on a thread of its own, where a panic costs what was being
//! made and not the program. What reads a picture out of a workbook is made
//! by others and not for files that mean harm; zcel's panic hook ends the
//! program on any panic but one on such a thread (see [`is_guarded`]).

use std::cell::Cell;

thread_local! {
    static GUARDED: Cell<bool> = const { Cell::new(false) };
}

/// Whether a panic on this thread is caught and costs only the picture being
/// made. The program's panic hook asks: any other panic ends zcel.
pub fn is_guarded() -> bool {
    GUARDED.try_with(Cell::get).unwrap_or(false)
}

// With `panic = "abort"` a damaged SVG, or a damaged image in JPEG XR, would
// end the program.
#[cfg(not(panic = "unwind"))]
compile_error!(
    "raster/guard.rs needs a build that unwinds: panics in what reads pictures are caught"
);

/// What `work` makes, on a thread named `name` with a stack of `stack`
/// bytes, or the usual one. `None` when it made nothing or ended in a panic.
pub(super) fn guarded<T: Send>(
    name: &str,
    stack: Option<usize>,
    work: impl FnOnce() -> Option<T> + Send,
) -> Option<T> {
    std::thread::scope(|scope| {
        let mut thread = std::thread::Builder::new().name(name.into());
        if let Some(stack) = stack {
            thread = thread.stack_size(stack);
        }
        thread
            .spawn_scoped(scope, || {
                GUARDED.set(true);
                work()
            })
            .ok()?
            .join()
            .ok()?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_no_more_than_nothing_made() {
        let none: Option<u8> = guarded("test", None, || panic!("caught, as it is meant to be"));
        assert_eq!(none, None);
        assert!(!is_guarded());
        assert_eq!(guarded("test", None, || is_guarded().then_some(7)), Some(7));
    }
}
