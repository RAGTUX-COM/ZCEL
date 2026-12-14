//! Motion: how a menu, flyout or dialog enters, from the durations and
//! curves of `docs/design.md` section 2.7. A flyout (a menu, a dropdown)
//! fades in and drops into place over `DURATION_FAST` on
//! `CURVE_DECELERATE_MID`; a dialog or pane fades in and rises into place
//! over `DURATION_GENTLE` on the same curve.
//!
//! GPUI's animations skip to their end when `App::reduce_motion` is set,
//! which `system::follow_system` sets from the system, so under reduced
//! motion everything appears at once.
//!
//! What GPUI cannot animate is not done: an element is animated only as
//! it appears, since an element that goes is gone at once (so nothing
//! leaves on `CURVE_ACCELERATE_MID`), and the hover and pressed styles of
//! an element change at once (so nothing changes colour over
//! `DURATION_FASTER`). The roadmap's "Waiting on others" says so.

use gpui::{
    Animation, AnimationElement, AnimationExt, Div, ElementId, IntoElement, ParentElement, Styled,
    div, px,
};

use super::tokens::{CURVE_DECELERATE_MID, Curve, DURATION_FAST, DURATION_GENTLE};

/// How a surface enters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Entrance {
    duration: std::time::Duration,
    curve: Curve,
    /// How far it travels into place, in logical pixels: down for a
    /// flyout, which drops from what opened it, up for a dialog.
    travel: f32,
}

/// A menu, a dropdown, a list that opens from a control.
pub(super) const FLYOUT: Entrance = Entrance {
    duration: DURATION_FAST,
    curve: CURVE_DECELERATE_MID,
    travel: -10.,
};

/// A dialog or a pane.
pub(super) const DIALOG: Entrance = Entrance {
    duration: DURATION_GENTLE,
    curve: CURVE_DECELERATE_MID,
    travel: 20.,
};

impl Entrance {
    /// Its opacity and its offset from its place, `progress` (0 to 1) of
    /// its time on.
    pub(super) fn at(self, progress: f32) -> (f32, f32) {
        let eased = self.curve.ease(progress);
        (eased, self.travel * (1. - eased))
    }
}

/// `overlay`, which is drawn over the window (its parts placed
/// absolutely), entering as `entrance` says each time it appears. `id`
/// names it; two overlays shown together need different ids.
pub(super) fn enter(
    overlay: impl IntoElement,
    id: impl Into<ElementId>,
    entrance: Entrance,
) -> AnimationElement<Div> {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(overlay)
        .with_animation(
            id,
            Animation::new(entrance.duration),
            move |layer, progress| {
                let (opacity, offset) = entrance.at(progress);
                layer.opacity(opacity).top(px(offset))
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbook::tokens::{DURATION_FAST, DURATION_GENTLE};

    #[test]
    fn flyouts_and_dialogs_use_the_documents_durations() {
        assert_eq!(FLYOUT.duration, DURATION_FAST);
        assert_eq!(DIALOG.duration, DURATION_GENTLE);
        assert_eq!(FLYOUT.curve, CURVE_DECELERATE_MID);
        assert_eq!(DIALOG.curve, CURVE_DECELERATE_MID);
    }

    #[test]
    fn an_entrance_ends_in_place_and_opaque() {
        for entrance in [FLYOUT, DIALOG] {
            let (opacity, offset) = entrance.at(0.);
            assert!(opacity.abs() < 1e-3 && (offset - entrance.travel).abs() < 1e-3);
            let (opacity, offset) = entrance.at(1.);
            assert!((opacity - 1.).abs() < 1e-3 && offset.abs() < 1e-2);
            // Decelerating: most of the way there at half time.
            assert!(entrance.at(0.5).0 > 0.8);
        }
        // A flyout drops down into place; a dialog rises.
        assert!(FLYOUT.at(0.).1 < 0. && DIALOG.at(0.).1 > 0.);
    }
}
