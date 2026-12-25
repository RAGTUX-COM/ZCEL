//! Pictures as the window paints them: unpacked on a background task by
//! `zcel_io::raster`, which refuses one larger than any picture is, and
//! held by gpui's asset cache once for all that show it. GPUI's own decoder
//! has no limits: it unpacks every frame of an animation, and whatever
//! size a file says it has.
//!
//! All windows together hold only so many dots. Pictures that have left
//! the screen are let go when they hold too many, and while very many are
//! on it at once each is held smaller.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{App, Context, RenderImage, Window};
use zcel_core::{Picture, PictureFormat};
use zcel_io::raster;

use super::Workbook;

/// The most dots a picture is held with: 64 MB.
const MOST: u64 = 16_000_000;
/// The fewest it is made smaller to, for others to have room.
const FEWEST: u64 = 250_000;
/// The dots all pictures may hold before they are held as small as that,
/// four bytes each. Twice as many are not held: the rest are not shown.
const ROOM: u64 = 256_000_000;

/// The dots held, and those being unpacked.
static HELD: AtomicU64 = AtomicU64::new(0);

/// A picture to paint.
#[derive(Clone)]
pub(super) struct ShownPicture {
    picture: Arc<Picture>,
    /// Of its bytes, so that pictures alike are held once.
    id: u64,
}

impl Hash for ShownPicture {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl ShownPicture {
    /// The image, once it is unpacked; the view that asks is drawn again
    /// then.
    pub(super) fn use_render_image(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let held = window.use_asset::<Unpacked>(self, cx)??;
        Some(held.image.clone())
    }

    fn let_go(&self, window: &mut Window, cx: &mut App) {
        let held = cx.fetch_asset::<Unpacked>(self).flatten();
        cx.remove_asset::<Unpacked>(self);
        if let Some(held) = held {
            cx.drop_image(held.image.clone(), Some(window));
        }
    }
}

/// Dots counted in [`HELD`] for as long as this lives.
struct Counted(u64);

impl Counted {
    fn new(dots: u64) -> Self {
        HELD.fetch_add(dots, Ordering::Relaxed);
        Self(dots)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        HELD.fetch_sub(self.0, Ordering::Relaxed);
    }
}

struct Held {
    image: Arc<RenderImage>,
    _dots: Counted,
}

/// How [`ShownPicture`]s are loaded.
enum Unpacked {}

impl gpui::Asset for Unpacked {
    type Source = ShownPicture;
    type Output = Option<Arc<Held>>;

    fn load(
        source: Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let picture = source.picture;
        async move {
            let most = most_dots(HELD.load(Ordering::Relaxed))?;
            let dots = raster::picture_dots(&picture)?.min(most);
            let dots = Counted::new(dots);
            let shown = raster::shown_picture(&picture, most)?;
            Some(Arc::new(Held {
                image: Arc::new(RenderImage::new(vec![shown.into_frame()])),
                _dots: dots,
            }))
        }
    }
}

/// The dots one more picture may have when all hold `held`.
fn most_dots(held: u64) -> Option<u64> {
    let left = ROOM.saturating_sub(held);
    (held < 2 * ROOM).then(|| (left / 16).clamp(FEWEST, MOST))
}

/// The pictures a window has shown.
#[derive(Default)]
pub(super) struct PictureImages {
    seen: Vec<Seen>,
    /// Counts the times the window was drawn.
    frame: u64,
}

struct Seen {
    picture: Arc<Picture>,
    /// What tells its bytes from others; `None` for one that cannot be
    /// painted.
    id: Option<u64>,
    /// The frame it was last asked for in.
    last: u64,
}

impl Seen {
    fn shown(&self) -> Option<ShownPicture> {
        let picture = self.picture.clone();
        self.id.map(|id| ShownPicture { picture, id })
    }
}

impl PictureImages {
    /// What the window paints for a picture. `None` for one it cannot, or
    /// one that says it is larger than any picture is; a metafile is drawn
    /// as marks and an SVG by `svgs.rs`.
    pub(super) fn get(&mut self, picture: &Arc<Picture>) -> Option<ShownPicture> {
        let frame = self.frame;
        if let Some(seen) = self
            .seen
            .iter_mut()
            .find(|s| Arc::ptr_eq(&s.picture, picture))
        {
            seen.last = frame;
            return seen.shown();
        }
        let can = !picture.format.is_metafile()
            && picture.format != PictureFormat::Svg
            && raster::picture_dots(picture).is_some();
        let id = can.then(|| {
            let mut hasher = DefaultHasher::new();
            picture.bytes.hash(&mut hasher);
            hasher.finish()
        });
        let seen = Seen {
            picture: picture.clone(),
            id,
            last: frame,
        };
        let shown = seen.shown();
        self.seen.push(seen);
        shown
    }

    /// [`Self::get`] of a picture that was asked for before.
    pub(super) fn seen(&self, picture: &Arc<Picture>) -> Option<ShownPicture> {
        let mut seen = self.seen.iter();
        seen.find(|s| Arc::ptr_eq(&s.picture, picture))?.shown()
    }

    /// Takes out the pictures not asked for since the frame before this
    /// one that nothing has any more, and the others, the longest ago
    /// first, while `too_many` says so.
    fn unseen(&mut self, mut too_many: impl FnMut() -> bool, mut let_go: impl FnMut(ShownPicture)) {
        self.frame += 1;
        self.seen.sort_by_key(|s| s.last);
        let mut at = 0;
        while let Some(seen) = self.seen.get(at)
            && seen.last + 1 < self.frame
        {
            if Arc::strong_count(&seen.picture) > 1 && !too_many() {
                at += 1;
                continue;
            }
            let gone = self.seen.remove(at);
            // Two alike share what is held.
            if !self.seen.iter().any(|s| s.id == gone.id)
                && let Some(shown) = gone.shown()
            {
                let_go(shown);
            }
        }
    }
}

impl Workbook {
    /// Lets go of pictures that have left the screen while all hold more
    /// than half of what they may.
    pub(super) fn drop_unseen_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawings.pictures.unseen(
            || HELD.load(Ordering::Relaxed) > ROOM / 2,
            |shown| shown.let_go(window, cx),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_held_smaller_the_more_there_are() {
        assert_eq!(most_dots(0), Some(MOST));
        let (mut held, mut shown) = (0, 0);
        while let Some(most) = most_dots(held) {
            held += most;
            shown += 1;
        }
        assert!(held < 2 * ROOM + MOST, "{held}");
        assert!(shown > 1000, "{shown} large pictures at once");
    }

    #[test]
    fn those_off_the_screen_go_first() {
        let picture = |n: u8| {
            let image = raster::Raster {
                width: 1,
                height: 1,
                rect: [0.; 4],
                rgba: vec![n, 0, 0, 255],
            };
            Arc::new(Picture::from_bytes(image.png().unwrap(), None).unwrap())
        };
        let all: Vec<_> = (0..4).map(picture).collect();
        let mut images = PictureImages::default();
        for picture in &all {
            assert!(images.get(picture).is_some());
        }
        images.unseen(|| true, |_| panic!("just shown"));
        images.get(&all[2]);
        images.unseen(|| false, |_| panic!("there is room"));
        images.get(&all[2]);
        let mut gone = Vec::new();
        images.unseen(|| true, |shown| gone.push(shown.picture));
        assert_eq!(gone, [all[0].clone(), all[1].clone(), all[3].clone()]);
        assert!(images.seen(&all[2]).is_some());
        // One deleted for good goes whether or not there is room.
        drop((all, gone));
        images.frame += 2;
        images.unseen(|| false, |_| {});
        assert!(images.seen.is_empty());
    }
}
