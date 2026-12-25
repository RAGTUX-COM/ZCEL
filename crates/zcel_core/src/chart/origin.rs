//! The part of its file a chart was read from, kept beside what the chart
//! is now. A save writes the chart into this text and not into what the
//! last save made of it: what was set by hand and undone since is then
//! gone from the file too.

use std::sync::Arc;

/// A chart's part as it was read.
#[derive(PartialEq)]
pub struct OriginPart {
    pub xml: String,
    /// The palette and the style named beside it.
    pub palette: u32,
    pub style: Option<u32>,
}

/// The part a chart was read from; none for a chart made here. It says
/// nothing of what the chart is, so two charts that differ in it alone
/// are the same.
#[derive(Clone, Default)]
pub struct Origin(Option<Arc<OriginPart>>);

impl Origin {
    pub fn new(part: OriginPart) -> Self {
        Self(Some(Arc::new(part)))
    }

    pub fn part(&self) -> Option<&OriginPart> {
        self.0.as_deref()
    }
}

impl PartialEq for Origin {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bytes = self.0.as_ref().map(|p| p.xml.len());
        f.debug_tuple("Origin").field(&bytes).finish()
    }
}
