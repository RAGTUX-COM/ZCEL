//! The sums that say whether what newer versions keep beside a chart's
//! records is still what the records are ([MS-XLS] 2.5.236, [MS-OSHARED]
//! 2.4.3).

use super::super::reader::Bytes;

const TABLE: [u32; 256] = {
    let mut out = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut value = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            let carry = value >> 31 != 0;
            value <<= 1;
            if carry {
                value ^= 0xAF;
            }
            bit += 1;
        }
        out[i] = value & 0xFFFF;
        i += 1;
    }
    out
};

fn sum(data: &[u8]) -> u32 {
    data.iter().fold(0, |sum, byte| {
        (sum << 8) ^ TABLE[(sum >> 24) as usize ^ usize::from(*byte)]
    })
}

/// The sum of a line's record, of an area's and of its numbered
/// properties, each empty where there is none; `None` for one that takes
/// more than they say.
pub(super) fn of(line: &[u8], area: &[u8], gel: &[u8]) -> Option<u32> {
    let mut data = Vec::new();
    if let Some(line) = line.get(..12) {
        // No line is another number here than in the record.
        let kind = if line[4] == 5 { 0xFF } else { line[4] };
        data.extend([line[10], kind, line[6].wrapping_add(1), line[8] & 1]);
        data.extend(&line[..4]);
    }
    if let Some(area) = area.get(..16).filter(|a| a[10] & 1 == 0) {
        inside(&mut data, &area[..8], area[8], gel)?;
    }
    Some(sum(&data))
}

/// The same of a marker's record and the area's beside it.
pub(super) fn of_marker(marker: &[u8], area: &[u8], gel: &[u8]) -> Option<u32> {
    let mut data = Vec::new();
    if let (Some(area), Some(colors)) = (area.get(..16), marker.get(..8)) {
        inside(&mut data, colors, area[8], gel)?;
    }
    Some(sum(&data))
}

fn inside(data: &mut Vec<u8>, colors: &[u8], pattern: u8, gel: &[u8]) -> Option<()> {
    if gel.is_empty() {
        data.extend(colors);
        data.push(pattern);
        return Some(());
    }
    let numbers = numbers(gel);
    let of = |id: u16| numbers.iter().find(|(found, _)| *found == id);
    let mut put = |id: u16, value: u32| {
        data.extend(u32::from(id).to_le_bytes());
        data.extend(value.to_le_bytes());
    };
    for id in (0x0180..0x019D).chain(0x019E..0x01A8) {
        let value = of(id).map_or(0, |(_, value)| *value);
        // An image, a name and a list of colours are in it otherwise.
        if matches!(id, 0x0186 | 0x0187 | 0x0197) && value != 0 {
            return None;
        }
        put(id, value);
    }
    let flags = of(0x01BF).map_or(0, |(_, value)| *value);
    for (id, bit) in [(0x01BB, 4), (0x01BD, 2), (0x01BE, 1)] {
        put(id, flags >> bit & 1);
    }
    Some(())
}

/// The numbered properties of a fill, the older first.
fn numbers(gel: &[u8]) -> Vec<(u16, u32)> {
    let mut out = Vec::new();
    let mut r = Bytes(gel);
    while let (Some(head), Some(_), Some(size)) = (r.u16(), r.u16(), r.u32()) {
        let Some(data) = r.take((size as usize).min(r.0.len())) else {
            break;
        };
        let (list, _) = data.as_chunks::<6>();
        for one in list.iter().take(usize::from(head >> 4)) {
            let id = u16::from_le_bytes([one[0], one[1]]) & 0x3FFF;
            out.push((id, u32::from_le_bytes([one[2], one[3], one[4], one[5]])));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Excel wrote beside these.
    #[test]
    fn sums_are_those_excel_writes() {
        let line = [0, 0, 0, 0, 5, 0, 0xFF, 0xFF, 0x0C, 0, 0x4D, 0];
        assert_eq!(of(&line, &[], &[]), Some(0xE638_89AA));
        let none = [
            0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x4E, 0, 0x4D, 0,
        ];
        assert_eq!(of(&line, &none, &[]), Some(0x03AC_5DC1));
    }
}
