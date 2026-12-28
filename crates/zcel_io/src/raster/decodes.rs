//! Pictures unpacked for drawing. A small file can hold a picture that
//! takes half a gigabyte unpacked and show it in any number of shapes, each
//! of which is drawn on a thread of its own. So pictures alike are unpacked
//! once for all the drawings under way, a drawing waits until there is room
//! for its largest, and one drawing unpacks only so much.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use zcel_core::Picture;
use zcel_core::shape::effect::Tint;
use zcel_core::shape::mark::{Mark, Paint};

use super::{MOST_DOTS, Samples, decode, dots_of};
use crate::pdf::FontBook;

/// The most dots drawings under way take between them.
const MOST_AT_ONCE: u64 = 2 * MOST_DOTS;

/// The most dots one drawing unpacks. A group of twenty of the largest
/// photographs has them; one of more is drawn without the rest.
const MOST_A_DRAWING: u64 = 20 * MOST_DOTS;

/// A picture and what its colours are put through.
type Tinted = (Arc<Picture>, Arc<[Tint]>);

/// A picture unpacked, or being so by the first that asked.
type Slot = Arc<OnceLock<Option<Arc<Samples>>>>;

struct Kept {
    of: Tinted,
    dots: u64,
    slot: Slot,
}

#[derive(Default)]
struct Pool {
    /// Dots promised to the drawings under way.
    taken: u64,
    /// Drawings under way or waiting to be.
    drawings: usize,
    /// The pictures last asked for, the latest last. Let go when nothing
    /// is being drawn.
    kept: Vec<Kept>,
}

static POOL: Mutex<Pool> = Mutex::new(Pool {
    taken: 0,
    drawings: 0,
    kept: Vec::new(),
});
static ROOM: Condvar = Condvar::new();

fn pool() -> MutexGuard<'static, Pool> {
    POOL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One drawing's right to unpack pictures.
pub(super) struct Decodes {
    taken: u64,
    /// How many dots more it may unpack.
    left: u64,
}

impl Decodes {
    /// Waits until there is room for the largest picture in `marks`.
    pub(super) fn of(marks: &[Mark]) -> Self {
        Self::for_dots(largest(marks))
    }

    /// Waits until there is room for a picture of `taken` dots.
    pub(super) fn for_dots(taken: u64) -> Self {
        let mut pool = pool();
        pool.drawings += 1;
        while pool.taken > 0 && pool.taken + taken > MOST_AT_ONCE {
            pool = ROOM.wait(pool).unwrap_or_else(PoisonError::into_inner);
        }
        pool.taken += taken;
        Self {
            taken,
            left: MOST_A_DRAWING,
        }
    }

    /// The samples of `picture` put through `tints`.
    pub(super) fn samples(
        &mut self,
        picture: &Arc<Picture>,
        tints: &Arc<[Tint]>,
        fonts: &FontBook,
    ) -> Option<Arc<Samples>> {
        let (slot, new) = slot(picture, tints)?;
        if let Some(dots) = new {
            self.left = self.left.checked_sub(dots)?;
        }
        slot.get_or_init(|| decode(picture, tints, fonts).map(Arc::new))
            .clone()
    }
}

impl Drop for Decodes {
    fn drop(&mut self) {
        let mut pool = pool();
        pool.taken -= self.taken;
        pool.drawings -= 1;
        if pool.drawings == 0 {
            pool.kept = Vec::new();
        }
        drop(pool);
        ROOM.notify_all();
    }
}

/// Where the samples of a picture are or go, with its dots if it is not
/// one of those kept. `None` when it cannot be read.
fn slot(picture: &Arc<Picture>, tints: &Arc<[Tint]>) -> Option<(Slot, Option<u64>)> {
    let mut pool = pool();
    let of = |k: &Kept| is_same(&k.of.0, picture) && k.of.1 == *tints;
    if let Some(at) = pool.kept.iter().position(of) {
        let found = pool.kept.remove(at);
        let slot = found.slot.clone();
        pool.kept.push(found);
        return Some((slot, None));
    }
    let dots = dots_of(picture)?;
    let slot = Slot::default();
    pool.kept.push(Kept {
        of: (picture.clone(), tints.clone()),
        dots,
        slot: slot.clone(),
    });
    let mut all: u64 = pool.kept.iter().map(|k| k.dots).sum();
    while all > MOST_DOTS && pool.kept.len() > 1 {
        all -= pool.kept.remove(0).dots;
    }
    Some((slot, Some(dots)))
}

/// Whether two pictures are alike, though a file has each in a part of its
/// own.
fn is_same(a: &Arc<Picture>, b: &Arc<Picture>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

/// The dots of the largest picture in `marks`.
pub(super) fn largest(marks: &[Mark]) -> u64 {
    let of = |mark: &Mark| match mark {
        Mark::Fill { paint, .. } | Mark::Stroke { paint, .. } => match paint {
            Paint::Picture { picture, .. } => dots_of(picture).unwrap_or(0),
            _ => 0,
        },
        Mark::Layer { marks, .. } => largest(marks),
        Mark::Text { .. } => 0,
    };
    marks.iter().map(of).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(side: u32) -> Arc<Picture> {
        let bytes = crate::raster::tests::bare_bitmap(side);
        Arc::new(Picture::from_bytes(bytes, None).unwrap())
    }

    #[test]
    fn pictures_alike_are_unpacked_once_while_any_is_drawn() {
        let (one, same) = (picture(64), picture(64));
        assert!(!Arc::ptr_eq(&one, &same));
        let none: Arc<[Tint]> = Arc::new([]);
        let gray: Arc<[Tint]> = Arc::new([Tint::Gray]);
        let fonts = FontBook::system();
        let (mut a, mut b) = (Decodes::of(&[]), Decodes::of(&[]));
        let first = a.samples(&one, &none, fonts).unwrap();
        assert!(Arc::ptr_eq(
            &first,
            &b.samples(&same, &none, fonts).unwrap()
        ));
        assert!(!Arc::ptr_eq(
            &first,
            &b.samples(&same, &gray, fonts).unwrap()
        ));
        assert_eq!(a.left, MOST_A_DRAWING - 64 * 64);
    }

    /// What is unpacked is not held for each picture of a drawing, nor
    /// without end.
    #[test]
    fn a_drawing_unpacks_only_so_much() {
        let none: Arc<[Tint]> = Arc::new([]);
        let mut decodes = Decodes::of(&[]);
        decodes.left = 1000;
        let fonts = FontBook::system();
        assert!(decodes.samples(&picture(30), &none, fonts).is_some());
        assert!(decodes.samples(&picture(31), &none, fonts).is_none());
        assert_eq!(dots_of(&picture(12_000)), None);
    }

    /// Drawings with large pictures wait for each other; one too large to
    /// share the room still gets its turn.
    #[test]
    fn large_pictures_are_drawn_a_few_at_a_time() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let large = picture(10_000);
        let mark = Mark::Fill {
            path: Vec::new(),
            paint: Paint::Picture {
                picture: large,
                to_image: zcel_core::shape::mark::Affine::IDENTITY,
                tiled: false,
                alpha: 1.,
                tints: Arc::new([]),
            },
        };
        let (now, most) = (AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let _room = Decodes::of(std::slice::from_ref(&mark));
                    let here = now.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(here, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    now.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(now.load(Ordering::SeqCst), 0);
        assert!(most.load(Ordering::SeqCst) <= MOST_AT_ONCE / 100_000_000);
    }
}
