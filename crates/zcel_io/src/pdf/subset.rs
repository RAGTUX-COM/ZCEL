//! Subsetting a TrueType face for embedding: a font of the face's own
//! tables with every glyph the page does not use (nor any glyph a used
//! composite glyph is built from) emptied, so glyph ids stay as they were
//! and the PDF can name glyphs by their ids. Only the tables a PDF reader
//! needs to draw are kept.

use std::collections::BTreeSet;

use ttf_parser::Tag;

/// Tables a subset keeps when the face has them; `head`, `hhea`, `maxp`,
/// `hmtx`, `loca` and `glyf` are required.
const KEPT: [&[u8; 4]; 10] = [
    b"OS/2", b"cvt ", b"fpgm", b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp", b"prep",
];

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// Where each glyph's outline lies in `glyf`, from `loca`: `count + 1`
/// offsets.
fn offsets(loca: &[u8], long: bool, count: usize) -> Option<Vec<usize>> {
    (0..=count)
        .map(|i| {
            if long {
                u32_at(loca, i * 4).map(|v| v as usize)
            } else {
                u16_at(loca, i * 2).map(|v| v as usize * 2)
            }
        })
        .collect()
}

/// The glyphs a composite glyph's outline is made of.
fn components(glyph: &[u8]) -> Vec<u16> {
    const ARGS_ARE_WORDS: u16 = 0x0001;
    const HAVE_SCALE: u16 = 0x0008;
    const MORE: u16 = 0x0020;
    const HAVE_XY_SCALE: u16 = 0x0040;
    const HAVE_TWO_BY_TWO: u16 = 0x0080;
    let mut out = Vec::new();
    let contours = u16_at(glyph, 0).map_or(0, |v| v as i16);
    if contours >= 0 {
        return out;
    }
    let mut at = 10;
    while let (Some(flags), Some(id)) = (u16_at(glyph, at), u16_at(glyph, at + 2)) {
        out.push(id);
        at += 4 + if flags & ARGS_ARE_WORDS != 0 { 4 } else { 2 };
        at += if flags & HAVE_SCALE != 0 {
            2
        } else if flags & HAVE_XY_SCALE != 0 {
            4
        } else if flags & HAVE_TWO_BY_TWO != 0 {
            8
        } else {
            0
        };
        if flags & MORE == 0 {
            break;
        }
    }
    out
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// A font holding face `index` of `data` with only the glyphs in `used`
/// (and glyph 0, and what composite glyphs need) left in. `None` if the
/// face is not TrueType or cannot be read.
pub(crate) fn subset(data: &[u8], index: u32, used: &BTreeSet<u16>) -> Option<Vec<u8>> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let raw = face.raw_face();
    let table = |tag: &[u8; 4]| raw.table(Tag::from_bytes(tag));
    let head = table(b"head")?;
    let maxp = table(b"maxp")?;
    let loca = table(b"loca")?;
    let glyf = table(b"glyf")?;
    let count = usize::from(u16_at(maxp, 4)?);
    let long = u16_at(head, 50)? != 0;
    let at = offsets(loca, long, count)?;
    let glyph = |g: usize| -> &[u8] {
        let (a, b) = (at[g], at[g + 1]);
        glyf.get(a..b.max(a)).unwrap_or(&[])
    };

    // The glyphs to keep: those used, glyph 0, and the parts of each.
    let mut keep: BTreeSet<u16> = used
        .iter()
        .copied()
        .filter(|&g| usize::from(g) < count)
        .collect();
    keep.insert(0);
    let mut pending: Vec<u16> = keep.iter().copied().collect();
    while let Some(g) = pending.pop() {
        for part in components(glyph(usize::from(g))) {
            if usize::from(part) < count && keep.insert(part) {
                pending.push(part);
            }
        }
    }

    let mut new_glyf = Vec::new();
    let mut new_loca = Vec::with_capacity((count + 1) * 4);
    for g in 0..count {
        new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
        if keep.contains(&(g as u16)) {
            new_glyf.extend_from_slice(glyph(g));
            while new_glyf.len() % 4 != 0 {
                new_glyf.push(0);
            }
        }
    }
    new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
    let mut new_head = head.to_vec();
    // Long offsets, and the whole font's checksum filled in last.
    new_head
        .get_mut(50..52)?
        .copy_from_slice(&1u16.to_be_bytes());
    new_head.get_mut(8..12)?.copy_from_slice(&[0; 4]);

    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    for tag in KEPT {
        let bytes = match tag {
            b"glyf" => new_glyf.clone(),
            b"loca" => new_loca.clone(),
            b"head" => new_head.clone(),
            _ => match table(tag) {
                Some(t) => t.to_vec(),
                None => continue,
            },
        };
        tables.push((*tag, bytes));
    }
    // A `post` table of version 3: no glyph names.
    if let Some(post) = table(b"post").filter(|p| p.len() >= 32) {
        let mut p = post[..32].to_vec();
        p[..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
        tables.push((*b"post", p));
    }
    tables.sort_by_key(|t| t.0);

    let n = tables.len() as u16;
    let mut power = 1u16;
    let mut log = 0u16;
    while power * 2 <= n {
        power *= 2;
        log += 1;
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&n.to_be_bytes());
    out.extend_from_slice(&(power * 16).to_be_bytes());
    out.extend_from_slice(&log.to_be_bytes());
    out.extend_from_slice(&(n * 16 - power * 16).to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    let mut head_at = None;
    for (tag, bytes) in &tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&checksum(bytes).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        if tag == b"head" {
            head_at = Some(offset);
        }
        body.extend_from_slice(bytes);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    out.extend_from_slice(&body);
    let adjust = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    let head_at = head_at?;
    out.get_mut(head_at + 8..head_at + 12)?
        .copy_from_slice(&adjust.to_be_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_glyphs_name_their_parts() {
        // Two components: glyph 5 with byte arguments, then glyph 9 with
        // word arguments and a scale.
        let mut g = Vec::new();
        g.extend_from_slice(&(-1i16).to_be_bytes());
        g.extend_from_slice(&[0; 8]);
        g.extend_from_slice(&0x0020u16.to_be_bytes());
        g.extend_from_slice(&5u16.to_be_bytes());
        g.extend_from_slice(&[0, 0]);
        g.extend_from_slice(&0x0009u16.to_be_bytes());
        g.extend_from_slice(&9u16.to_be_bytes());
        g.extend_from_slice(&[0; 6]);
        assert_eq!(components(&g), [5, 9]);
        assert!(components(&[0, 1, 0, 0]).is_empty());
    }

    #[test]
    fn checksums_add_big_endian_words() {
        assert_eq!(checksum(&[0, 0, 0, 1, 0, 0, 0, 2]), 3);
        assert_eq!(checksum(&[1]), 0x0100_0000);
    }
}
