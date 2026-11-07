/// Identifies a sheet within a [`Book`](crate::Book). Ids stay the same
/// when sheets are renamed or reordered, and are never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetId(pub(crate) u32);
