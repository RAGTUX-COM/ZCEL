//! The ribbon's logic, apart from drawing it: what its tabs, groups and
//! controls are (`content`), what each shows for the selection
//! (`facts`), and how the groups of a tab fold as the window narrows
//! (`fold`). None of it needs a window; `docs/design-ribbon.md` is the
//! specification.

pub mod content;
pub mod display;
pub mod facts;
pub mod fold;
pub mod group_off;
pub mod keytips;
pub mod letters;
pub mod model;
pub mod steps;
pub mod tabs;
pub mod typing;
