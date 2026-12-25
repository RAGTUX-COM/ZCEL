//! A sheet's drawings as a list that remembers what is worked out from all
//! of them: where each is, and which option buttons go together. Both are
//! asked for by every control each time a sheet is drawn, and going through
//! the list for each would take the square of their number. Any change
//! forgets them.

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

use crate::control::ControlKind;
use crate::{Anchor, Drawing, DrawingId, DrawingKind, Marker};

/// Fewer than this are gone through quicker than looked up.
const FEW: usize = 32;

/// The most group boxes looked at around each option button; a sheet that
/// has more is made to have them.
const MAX_BOXES: usize = 4096;

/// Back to front.
#[derive(Default)]
pub(super) struct DrawingList {
    list: Vec<Drawing>,
    places: OnceLock<HashMap<DrawingId, usize>>,
    options: OnceLock<OptionGroups>,
}

/// The option buttons of a sheet, those that go together in one group.
#[derive(Default)]
struct OptionGroups {
    groups: Vec<OptionGroup>,
    /// The group of each and its place there.
    of: HashMap<DrawingId, (usize, usize)>,
}

/// Option buttons of which one at a time is chosen, in the order they are
/// numbered.
#[derive(Default)]
pub(super) struct OptionGroup {
    pub members: Vec<DrawingId>,
    /// The formula of the cell they are linked to.
    pub link: Option<String>,
}

impl DrawingList {
    /// Where the drawing `id` is in the list.
    pub(super) fn place(&self, id: DrawingId) -> Option<usize> {
        if self.list.len() < FEW {
            return self.list.iter().position(|d| d.id == id);
        }
        let places = self.places.get_or_init(|| {
            self.list
                .iter()
                .zip(0..)
                .map(|(d, at)| (d.id, at))
                .collect()
        });
        places.get(&id).copied()
    }

    /// The drawing `id`, to change anything of it but its id.
    pub(super) fn one_mut(&mut self, id: DrawingId) -> Option<&mut Drawing> {
        let at = self.place(id)?;
        self.options.take();
        self.list.get_mut(at)
    }

    /// The group the option button `id` is in, and its place there.
    pub(super) fn option_group(&self, id: DrawingId) -> Option<(&OptionGroup, usize)> {
        let options = self.options.get_or_init(|| OptionGroups::of(&self.list));
        let (group, place) = options.of.get(&id)?;
        Some((&options.groups[*group], *place))
    }
}

impl OptionGroups {
    /// Those in the same group box, or those in none.
    fn of(list: &[Drawing]) -> Self {
        let mut out = Self::default();
        let mut boxes = Vec::new();
        for (at, d) in list.iter().enumerate() {
            if let DrawingKind::Control(c) = &d.kind
                && c.kind == ControlKind::GroupBox
                && let Some(corners) = corners(&d.anchor)
            {
                boxes.push((at, corners));
            }
        }
        boxes.truncate(MAX_BOXES);
        // By the box around it.
        let mut places: HashMap<Option<usize>, usize> = HashMap::new();
        for d in list {
            let DrawingKind::Control(control) = &d.kind else {
                continue;
            };
            if control.kind != ControlKind::Option {
                continue;
            }
            // The smallest box around it is the last one inside of the
            // others.
            let mut found: Option<&(usize, (Marker, Marker))> = None;
            if let Some(own) = corners(&d.anchor) {
                for one in &boxes {
                    if encloses(&one.1, &own) && found.is_none_or(|f| encloses(&f.1, &one.1)) {
                        found = Some(one);
                    }
                }
            }
            let group = *places.entry(found.map(|(at, _)| *at)).or_insert_with(|| {
                out.groups.push(OptionGroup::default());
                out.groups.len() - 1
            });
            let members = &mut out.groups[group];
            out.of.insert(d.id, (group, members.members.len()));
            members.members.push(d.id);
            if members.link.is_none() {
                members.link.clone_from(&control.link);
            }
        }
        out
    }
}

fn corners(anchor: &Anchor) -> Option<(Marker, Marker)> {
    match anchor {
        Anchor::TwoCell { from, to, .. } => Some((*from, *to)),
        _ => None,
    }
}

/// Whether the second lies in the first, and does not start with it.
fn encloses((a, b): &(Marker, Marker), (c, d): &(Marker, Marker)) -> bool {
    a != c
        && (a.col, a.col_off) <= (c.col, c.col_off)
        && (a.row, a.row_off) <= (c.row, c.row_off)
        && (b.col, b.col_off) >= (d.col, d.col_off)
        && (b.row, b.row_off) >= (d.row, d.row_off)
}

impl From<Vec<Drawing>> for DrawingList {
    fn from(list: Vec<Drawing>) -> Self {
        Self {
            list,
            ..Self::default()
        }
    }
}

impl Deref for DrawingList {
    type Target = Vec<Drawing>;

    fn deref(&self) -> &Vec<Drawing> {
        &self.list
    }
}

impl DerefMut for DrawingList {
    fn deref_mut(&mut self) -> &mut Vec<Drawing> {
        self.places.take();
        self.options.take();
        &mut self.list
    }
}

impl Clone for DrawingList {
    fn clone(&self) -> Self {
        self.list.clone().into()
    }
}

impl PartialEq for DrawingList {
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list
    }
}

impl std::fmt::Debug for DrawingList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.list.fmt(f)
    }
}
