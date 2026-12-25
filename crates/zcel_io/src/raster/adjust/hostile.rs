//! Images in JPEG XR made to do harm, given to the reader the way a
//! workbook's are.

use super::*;

/// Bits written from the highest down, as a codestream has them.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    used: u32,
}

impl Bits {
    fn put(&mut self, value: u64, count: u32) {
        for at in (0..count).rev() {
            if self.used.is_multiple_of(8) {
                self.bytes.push(0);
            }
            let bit = ((value >> at) & 1) as u8;
            *self.bytes.last_mut().unwrap() |= bit << (7 - self.used % 8);
            self.used += 1;
        }
    }
}

/// A codestream that says it is so wide and high, grey or in three colours
/// kept whole, of which only the coarsest band is there: its head, one
/// tile's start, and `zeros` bytes of nothing, which read as that band.
fn claim(width: u32, height: u32, colours: bool, zeros: usize) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.bytes.extend_from_slice(b"WMPHOTO\0");
    bits.used = 64;
    // The version, no tiles, in the order of the image, no index table, no
    // overlap, sizes of 32 bits, long words, no margins, no alpha.
    for (value, count) in [
        (1, 4),
        (0, 1),
        (1, 3),
        (0, 6),
        (0, 2),
        (0, 1),
        (1, 1),
        (0, 6),
    ] {
        bits.put(value, count);
    }
    bits.put(if colours { 7 } else { 0 }, 4);
    bits.put(1, 4);
    bits.put(u64::from(width - 1), 32);
    bits.put(u64::from(height - 1), 32);
    // The plane: its colours, not scaled, the coarsest band alone, one
    // step for it throughout.
    bits.put(if colours { 3 } else { 0 }, 3);
    bits.put(0, 1);
    bits.put(3, 4);
    if colours {
        bits.put(0, 8);
    }
    bits.put(1, 1);
    if colours {
        bits.put(0, 2);
    }
    bits.put(1, 8);
    let mut bytes = bits.bytes;
    // Nothing more before the tile, and its start.
    bytes.extend_from_slice(&[0, 0, 0, 0, 1, 0]);
    bytes.resize(bytes.len() + zeros, 0);
    bytes
}

/// `codestream` in a file, as a workbook keeps it: the head, the codestream,
/// then the directory with what `entries` adds to where the image is.
fn filed(codestream: &[u8], entries: &[(u16, u32)]) -> Vec<u8> {
    let mut file = Vec::from(*b"II\xbc\x01");
    file.extend((8 + codestream.len() as u32).to_le_bytes());
    file.extend_from_slice(codestream);
    let mut all = vec![(0xbcc0, 8), (0xbcc1, codestream.len() as u32)];
    all.extend_from_slice(entries);
    file.extend((all.len() as u16).to_le_bytes());
    for (tag, value) in all {
        file.extend(tag.to_le_bytes());
        file.extend(4u16.to_le_bytes());
        file.extend(1u32.to_le_bytes());
        file.extend(value.to_le_bytes());
    }
    file.extend([0; 4]);
    file
}

/// Bytes at which reading panics, in tests: no file is known to make the
/// reader do so.
pub(super) const PANICS: &[u8] = b"II\xbc\x01 and a panic";

/// A panic in the reader is the picture's loss alone: the test goes on,
/// and so does reading.
#[test]
fn a_panic_costs_only_the_image() {
    assert!(Original(PANICS.into()).pixels().is_none());
    assert!(!super::super::guard::is_guarded());
    let after = Original(filed(&claim(16, 16, false, 16), &[]).into());
    assert_eq!(after.pixels().map(|i| i.dimensions()), Some((16, 16)));
}
