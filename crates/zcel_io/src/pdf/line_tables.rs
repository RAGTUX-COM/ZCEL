//! What a font's own tables say of the height of a line of it, which is
//! what Windows sizes a line by and so what Excel sizes a row by: the
//! `OS/2` table's Windows ascent and descent, the `hhea` table's ascender,
//! descender and line gap, and the `VDMX` table's whole-pixel ascent and
//! descent at the sizes the font was hinted for.

use fontdb::{Family, Query};
use ttf_parser::Tag;

use super::fonts::FontBook;

/// The line of a font, in its design units but for `device`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineTables {
    pub units_per_em: u16,
    pub win_ascent: u16,
    pub win_descent: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
    /// The `VDMX` rows Windows uses on a screen of square pixels: a size
    /// in pixels to the em, and the highest and the lowest pixel row of
    /// the font at that size (`yMax`, and `yMin`, which is negative).
    pub device: Vec<(u16, i16, i16)>,
}

fn be_u16(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn be_i16(data: &[u8], at: usize) -> Option<i16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(i16::from_be_bytes([bytes[0], bytes[1]]))
}

/// The rows of a `VDMX` table for square pixels. Windows takes the first
/// ratio record that is for its character set (`bCharSet` 1) and covers
/// 1:1, or every ratio; a record for another set is passed over, which
/// is why Tahoma, whose only record says 0, is sized by its design
/// metrics.
fn device_rows(table: &[u8]) -> Vec<(u16, i16, i16)> {
    let read = || {
        let ratios = usize::from(be_u16(table, 4)?);
        let pick = (0..ratios).find(|i| {
            let Some(r) = table.get(6 + 4 * i..10 + 4 * i) else {
                return false;
            };
            let (set, x, y_start, y_end) = (r[0], r[1], r[2], r[3]);
            let all = (x, y_start, y_end) == (0, 0, 0);
            set == 1 && (all || (x == 1 && y_start <= 1 && 1 <= y_end))
        })?;
        let group = usize::from(be_u16(table, 6 + 4 * ratios + 2 * pick)?);
        let count = usize::from(be_u16(table, group)?);
        let mut rows = Vec::with_capacity(count);
        for i in 0..count {
            let at = group + 4 + 6 * i;
            rows.push((
                be_u16(table, at)?,
                be_i16(table, at + 2)?,
                be_i16(table, at + 4)?,
            ));
        }
        Some(rows)
    };
    read().unwrap_or_default()
}

/// `usWinAscent` and `usWinDescent` of an `OS/2` table. ttf-parser reads
/// them signed and negates the descent, which not every value a damaged
/// font may hold can be.
fn windows_line(os2: &[u8]) -> Option<(u16, u16)> {
    Some((be_u16(os2, 74)?, be_u16(os2, 76)?))
}

impl LineTables {
    /// Reads the tables of the face at `index` of the font file `data`.
    pub fn parse(data: &[u8], index: u32) -> Option<Self> {
        let face = ttf_parser::Face::parse(data, index).ok()?;
        let tables = face.tables();
        let raw = face.raw_face();
        let (win_ascent, win_descent) = windows_line(raw.table(Tag::from_bytes(b"OS/2"))?)?;
        let device = raw.table(Tag::from_bytes(b"VDMX"));
        Some(Self {
            units_per_em: face.units_per_em(),
            win_ascent,
            win_descent,
            ascender: tables.hhea.ascender,
            descender: tables.hhea.descender,
            line_gap: tables.hhea.line_gap,
            device: device.map(device_rows).unwrap_or_default(),
        })
    }
}

impl FontBook {
    /// The line of the regular face of `family`, when it is installed:
    /// read where the font lies, without keeping it.
    pub fn line_tables(&self, family: &str) -> Option<LineTables> {
        let families = [Family::Name(family)];
        let query = Query {
            families: &families,
            ..Query::default()
        };
        let db = self.database();
        let id = db.query(&query)?;
        let named = db.face(id)?.families.iter();
        if !named
            .map(|(name, _)| name)
            .any(|name| name.eq_ignore_ascii_case(family))
        {
            return None;
        }
        db.with_face_data(id, LineTables::parse).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `VDMX` table of two ratio records, the first for another
    /// character set, each with a group of its own.
    fn table(first_set: u8) -> Vec<u8> {
        let mut t: Vec<u8> = Vec::new();
        for v in [1u16, 2, 2] {
            t.extend(v.to_be_bytes());
        }
        t.extend([first_set, 1, 1, 1]);
        t.extend([1, 0, 0, 0]);
        // The groups follow the two offsets: at 18 and at 28.
        for v in [18u16, 28] {
            t.extend(v.to_be_bytes());
        }
        for (ppem, max, min) in [(9u16, 9i16, -2i16), (9, 8, -3)] {
            t.extend(1u16.to_be_bytes());
            t.extend([9, 9]);
            t.extend(ppem.to_be_bytes());
            t.extend(max.to_be_bytes());
            t.extend(min.to_be_bytes());
        }
        t
    }

    #[test]
    fn the_windows_line_is_unsigned_whatever_it_holds() {
        let mut os2 = vec![0; 78];
        os2[74..].copy_from_slice(&[0x07, 0x9C, 0x80, 0x00]);
        assert_eq!(windows_line(&os2), Some((1948, 0x8000)));
        assert_eq!(windows_line(&os2[..77]), None);
    }

    #[test]
    fn the_rows_are_those_of_the_first_record_for_windows_and_square_pixels() {
        assert_eq!(device_rows(&table(1)), [(9, 9, -2)]);
        // A record for another character set is passed over.
        assert_eq!(device_rows(&table(0)), [(9, 8, -3)]);
        // A table cut short gives none, and nothing is read past its end.
        let whole = table(1);
        assert_eq!(device_rows(&whole[..whole.len() - 1]), [(9, 9, -2)]);
        assert!(device_rows(&whole[..20]).is_empty());
        assert!(device_rows(&[]).is_empty());
    }
}
