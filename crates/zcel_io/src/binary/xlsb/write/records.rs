//! The records of an .xlsb part, written one after another.

use super::super::super::model::Color;

/// A part, or as much of it as is not in the file yet.
#[derive(Default)]
pub(in crate::binary) struct Records(pub Vec<u8>);

impl Records {
    pub(in crate::binary) fn put(&mut self, kind: u16, data: &[u8]) {
        if kind < 0x80 {
            self.0.push(kind as u8);
        } else {
            self.0
                .extend([(kind & 0x7F) as u8 | 0x80, (kind >> 7) as u8]);
        }
        let mut size = data.len();
        while size >= 0x80 {
            self.0.push(size as u8 | 0x80);
            size >>= 7;
        }
        self.0.push(size as u8);
        self.0.extend(data);
    }

    /// A record that says all by being there.
    pub(in crate::binary) fn mark(&mut self, kind: u16) {
        self.put(kind, &[]);
    }

    /// `inside` between the marks for what Excel 2010 added.
    pub(in crate::binary) fn newer(&mut self, inside: impl FnOnce(&mut Self)) {
        self.put(35, &[2, 14, 0, 0]);
        inside(self);
        self.mark(36);
    }
}

/// What records are made of.
pub(in crate::binary) trait Put {
    fn u16(&mut self, value: u16);
    fn u32(&mut self, value: u32);
    fn i32(&mut self, value: i32);
    fn f64(&mut self, value: f64);
    /// Characters of two bytes each.
    fn utf16(&mut self, text: &str);
    /// Text after its length.
    fn wide(&mut self, text: &str);
    /// The same of text there may be none of.
    fn wide_or_none(&mut self, text: Option<&str>);
    /// First and last row, first and last column.
    fn range(&mut self, range: [u32; 4]);
    fn ranges(&mut self, ranges: &[[u32; 4]]);
    /// Bytes after their count.
    fn sized(&mut self, bytes: &[u8]);
    fn color(&mut self, color: Color);
}

impl Put for Vec<u8> {
    fn u16(&mut self, value: u16) {
        self.extend(value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.extend(value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.extend(value.to_le_bytes());
    }

    fn f64(&mut self, value: f64) {
        self.extend(value.to_le_bytes());
    }

    fn utf16(&mut self, text: &str) {
        self.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    }

    fn wide(&mut self, text: &str) {
        self.u32(text.encode_utf16().count() as u32);
        self.utf16(text);
    }

    fn wide_or_none(&mut self, text: Option<&str>) {
        match text {
            Some(text) => self.wide(text),
            None => self.u32(u32::MAX),
        }
    }

    fn range(&mut self, range: [u32; 4]) {
        range.into_iter().for_each(|n| self.u32(n));
    }

    fn ranges(&mut self, ranges: &[[u32; 4]]) {
        self.u32(ranges.len() as u32);
        ranges.iter().for_each(|r| self.range(*r));
    }

    fn sized(&mut self, bytes: &[u8]) {
        self.u32(bytes.len() as u32);
        self.extend(bytes);
    }

    fn color(&mut self, color: Color) {
        // One by its place says that what follows is not its value: Excel
        // takes that in conditional formats, where it would be black.
        let (kind, index, tint, [r, g, b]) = match color {
            Color::None => {
                self.extend([0; 8]);
                return;
            }
            Color::Auto => {
                self.extend([1, 64, 0, 0, 0, 0, 0, 0]);
                return;
            }
            Color::Indexed(i) => (2, i as u8, 0., [0; 3]),
            Color::Rgb(rgb) => (5, 0xFF, 0., rgb),
            Color::Theme(i, tint) => (6, i as u8, tint, [0; 3]),
        };
        self.extend([kind, index]);
        self.extend(((tint * 32767.).round() as i16).to_le_bytes());
        self.extend([r, g, b, 0xFF]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_of_the_theme_do_not_say_they_are_black() {
        let bytes = |color| {
            let mut out = Vec::new();
            out.color(color);
            out
        };
        assert_eq!(bytes(Color::Theme(5, 0.))[..2], [6, 5]);
        assert_eq!(bytes(Color::Indexed(10))[..2], [2, 10]);
        let red = bytes(Color::Rgb([255, 0, 0]));
        assert_eq!(red, [5, 0xFF, 0, 0, 255, 0, 0, 255]);
    }
}
