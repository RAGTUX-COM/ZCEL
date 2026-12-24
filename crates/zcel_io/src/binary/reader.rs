//! Reading numbers and text out of a record's bytes, from the front. Every
//! read past the end is `None`: a record cut short is left out, and never
//! a panic.

/// What is left of a record.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub(super) fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(head)
    }

    fn fixed<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    pub(super) fn u8(&mut self) -> Option<u8> {
        self.fixed::<1>().map(|[b]| b)
    }

    pub(super) fn u16(&mut self) -> Option<u16> {
        self.fixed().map(u16::from_le_bytes)
    }

    pub(super) fn i16(&mut self) -> Option<i16> {
        self.fixed().map(i16::from_le_bytes)
    }

    pub(super) fn u32(&mut self) -> Option<u32> {
        self.fixed().map(u32::from_le_bytes)
    }

    pub(super) fn i32(&mut self) -> Option<i32> {
        self.fixed().map(i32::from_le_bytes)
    }

    pub(super) fn f64(&mut self) -> Option<f64> {
        self.fixed().map(f64::from_le_bytes)
    }

    /// `count` characters of two bytes each.
    pub(super) fn utf16(&mut self, count: usize) -> Option<String> {
        let bytes = self.take(count.checked_mul(2)?)?;
        let units: Vec<u16> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        Some(String::from_utf16_lossy(&units))
    }

    /// A byte that says how wide they are, then `count` characters of one
    /// byte or two: how .xls has text.
    pub(super) fn chars(&mut self, count: usize) -> Option<String> {
        if self.u8()? & 1 != 0 {
            return self.utf16(count);
        }
        Some(self.take(count)?.iter().map(|&b| char::from(b)).collect())
    }

    /// Text after its length in four bytes: how .xlsb has it.
    pub(super) fn wide(&mut self) -> Option<String> {
        let count = self.u32()?;
        self.utf16(usize::try_from(count).ok()?)
    }

    /// Like [`Bytes::wide`], for text there may be none of.
    pub(super) fn wide_or_none(&mut self) -> Option<Option<String>> {
        let mut ahead = *self;
        if ahead.u32()? == u32::MAX {
            *self = ahead;
            return Some(None);
        }
        self.wide().map(Some)
    }
}
