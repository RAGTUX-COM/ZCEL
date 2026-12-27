//! The records of an .xls workbook, written one after another, and what
//! they are made of ([MS-XLS] 2.1.4, 2.5).

use super::super::super::model::Color;
use super::super::CONTINUE;

/// The most a record holds; the rest goes into those that continue it.
pub(super) const MOST: usize = 8224;

/// Records, one after another.
#[derive(Default)]
pub(super) struct Records(pub Vec<u8>);

impl Records {
    /// A record; one of too much is continued wherever it is full.
    pub(super) fn put(&mut self, kind: u16, data: &[u8]) {
        self.one(kind, &data[..data.len().min(MOST)]);
        if let Some(rest) = data.get(MOST..) {
            for piece in rest.chunks(MOST) {
                self.one(CONTINUE, piece);
            }
        }
    }

    /// A record that says all by being there.
    pub(super) fn mark(&mut self, kind: u16) {
        self.one(kind, &[]);
    }

    /// A record of one number.
    pub(super) fn number(&mut self, kind: u16, value: u16) {
        self.one(kind, &value.to_le_bytes());
    }

    /// A record whose text or array ends in the pieces after the first.
    pub(super) fn pieces(&mut self, kind: u16, pieces: &[Vec<u8>]) {
        for (i, piece) in pieces.iter().enumerate() {
            self.one(if i == 0 { kind } else { CONTINUE }, piece);
        }
    }

    /// A record newer than the format, whose number comes again first.
    pub(super) fn newer(&mut self, kind: u16, data: &[u8]) {
        let mut out = Vec::with_capacity(data.len() + 12);
        out.u16(kind);
        out.extend([0; 10]);
        out.extend(data);
        self.put(kind, &out);
    }

    /// `data` is never longer than a record may be.
    fn one(&mut self, kind: u16, data: &[u8]) {
        debug_assert!(data.len() <= MOST);
        self.0.extend(kind.to_le_bytes());
        self.0.extend((data.len() as u16).to_le_bytes());
        self.0.extend(data);
    }
}

/// What a record holds, in pieces that are each full where neither a
/// character nor what belongs together is cut.
pub(super) struct Pieces(pub Vec<Vec<u8>>);

impl Pieces {
    pub(super) fn new(data: Vec<u8>) -> Self {
        Self(vec![data])
    }

    fn last(&mut self) -> &mut Vec<u8> {
        if self.0.is_empty() {
            self.0.push(Vec::new());
        }
        self.0.last_mut().expect("one was just put there")
    }

    /// Bytes that stay together.
    pub(super) fn whole(&mut self, data: &[u8]) {
        if self.last().len() + data.len() > MOST {
            self.0.push(Vec::new());
        }
        self.last().extend(data);
    }

    /// Characters, in one byte each where all of them fit: where they go
    /// on in another piece it says again which.
    pub(super) fn chars(&mut self, units: &[u16]) {
        let wide = is_wide(units);
        let size = if wide { 2 } else { 1 };
        let mut rest = units;
        while !rest.is_empty() {
            let room = (MOST - self.last().len().min(MOST)) / size;
            if room == 0 {
                self.0.push(vec![u8::from(wide)]);
                continue;
            }
            let (now, later) = rest.split_at(room.min(rest.len()));
            put_units(now, wide, self.last());
            rest = later;
        }
    }

    /// A text of the shared strings: its characters, and where its fonts
    /// change.
    pub(super) fn text(&mut self, text: &str, runs: &[(u16, u16)]) {
        let units = limited(text, 32_767);
        // Nor does a font start where the text ends.
        let runs = &runs[..runs.partition_point(|(at, _)| usize::from(*at) < units.len())];
        let mut head = Vec::new();
        head.u16(units.len() as u16);
        head.push(u8::from(is_wide(&units)) | u8::from(!runs.is_empty()) << 3);
        if !runs.is_empty() {
            head.u16(runs.len() as u16);
        }
        // What says how long the text is stays with its first character.
        if self.last().len() + head.len() + 2 > MOST {
            self.0.push(Vec::new());
        }
        self.last().extend(head);
        self.chars(&units);
        for (at, font) in runs {
            let mut run = Vec::new();
            run.u16(*at);
            run.u16(*font);
            self.whole(&run);
        }
    }
}

fn is_wide(units: &[u16]) -> bool {
    units.iter().any(|unit| *unit > 0xFF)
}

fn put_units(units: &[u16], wide: bool, out: &mut Vec<u8>) {
    if wide {
        out.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
    } else {
        out.extend(units.iter().map(|unit| *unit as u8));
    }
}

/// The characters of `text`, of which there may be `most`.
pub(super) fn limited(text: &str, most: usize) -> Vec<u16> {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.truncate(most);
    units
}

/// What records are made of.
pub(super) trait Put {
    fn u16(&mut self, value: u16);
    fn u32(&mut self, value: u32);
    fn f64(&mut self, value: f64);
    /// Text of at most 255 characters, after their number in one byte.
    fn short(&mut self, text: &str);
    /// Text after its length in two bytes.
    fn long(&mut self, text: &str);
    /// How wide the characters are, and they; their number is elsewhere.
    fn units(&mut self, units: &[u16]);
    /// Characters of two bytes each.
    fn utf16(&mut self, text: &str);
    /// First and last row, first and last column.
    fn range(&mut self, range: [u32; 4]);
    /// The same with one byte for each column.
    fn narrow_range(&mut self, range: [u32; 4]);
    /// The colour of a property newer than the format: its kind, tint and
    /// value.
    fn full_color(&mut self, color: Color);
    /// The same with the tint last.
    fn newer_color(&mut self, color: Color);
}

/// A colour's kind, value and tint.
pub(super) fn parts_of(color: Color) -> (u16, u32, f64) {
    match color {
        Color::None | Color::Auto => (0, 0, 0.),
        Color::Indexed(index) => (1, index, 0.),
        Color::Rgb([r, g, b]) => (2, u32::from_le_bytes([r, g, b, 0xFF]), 0.),
        Color::Theme(place, tint) => (3, place, tint),
    }
}

impl Put for Vec<u8> {
    fn u16(&mut self, value: u16) {
        self.extend(value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.extend(value.to_le_bytes());
    }

    fn f64(&mut self, value: f64) {
        self.extend(value.to_le_bytes());
    }

    fn short(&mut self, text: &str) {
        let units = limited(text, 255);
        self.push(units.len() as u8);
        self.units(&units);
    }

    fn long(&mut self, text: &str) {
        let units = limited(text, usize::from(u16::MAX));
        self.u16(units.len() as u16);
        self.units(&units);
    }

    fn units(&mut self, units: &[u16]) {
        let wide = is_wide(units);
        self.push(u8::from(wide));
        put_units(units, wide, self);
    }

    fn utf16(&mut self, text: &str) {
        self.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    }

    fn range(&mut self, range: [u32; 4]) {
        range.into_iter().for_each(|n| self.u16(n as u16));
    }

    fn narrow_range(&mut self, [r1, r2, c1, c2]: [u32; 4]) {
        self.u16(r1 as u16);
        self.u16(r2 as u16);
        self.extend([c1 as u8, c2 as u8]);
    }

    fn full_color(&mut self, color: Color) {
        let (kind, value, tint) = parts_of(color);
        self.u16(kind);
        self.extend(((tint * 32767.).round() as i16).to_le_bytes());
        self.u32(value);
        self.extend([0; 8]);
    }

    fn newer_color(&mut self, color: Color) {
        let (kind, value, tint) = parts_of(color);
        self.u32(kind.into());
        self.u32(value);
        self.f64(tint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_between_its_characters() {
        let mut pieces = Pieces::new(vec![0; MOST - 8]);
        // Three bytes before the text, so that half a character is left.
        pieces.text("\u{2603}\u{2603}\u{2603}\u{2603}", &[(0, 5), (2, 6)]);
        assert_eq!(pieces.0.len(), 2);
        assert_eq!(pieces.0[0].len(), MOST - 1);
        assert_eq!(pieces.0[1][..3], [1, 0x03, 0x26]);
        assert_eq!(pieces.0[1].len(), 1 + 3 * 2 + 8);
    }

    #[test]
    fn a_text_never_starts_at_the_end_of_a_record() {
        let mut pieces = Pieces::new(vec![0; MOST - 4]);
        pieces.text("ab", &[]);
        assert_eq!(pieces.0[0].len(), MOST - 4);
        assert_eq!(pieces.0[1], [2, 0, 0, b'a', b'b']);
    }
}
