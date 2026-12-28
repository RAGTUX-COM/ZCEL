//! Images in JPEG XR made to do harm, given to the reader the way a
//! workbook's are: each is read or refused, soon, and without a panic.
//! Most are read on the test's own thread ([`read`]), where a panic fails
//! the test; on the thread zcel reads them on it would only cost the image.

use std::io::Read;
use std::time::{Duration, Instant};

use super::*;

/// As long as reading one may take here. The largest image there is room
/// for takes a few seconds; none of these comes near it.
const SOON: Duration = Duration::from_secs(5);

/// The images Excel kept in `picture-adjustments.xlsx`.
fn excels() -> Vec<Vec<u8>> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-oracle/picture-adjustments.xlsx"
    );
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut all = Vec::new();
    for at in 0..zip.len() {
        let mut part = zip.by_index(at).unwrap();
        if part.name().unwrap().ends_with(".wdp") {
            let mut bytes = Vec::new();
            part.read_to_end(&mut bytes).unwrap();
            all.push(bytes);
        }
    }
    assert_eq!(all.len(), 2);
    all
}

/// Reads `bytes` on this thread and holds what comes of it to the bounds.
#[track_caller]
fn read(bytes: &[u8]) -> Option<RgbaImage> {
    let started = Instant::now();
    let image = read_jpeg_xr(bytes);
    let took = started.elapsed();
    assert!(took < SOON, "{took:?} for {} bytes", bytes.len());
    if let Some(image) = &image {
        let dots = u64::from(image.width()) * u64::from(image.height());
        assert!(dots <= MOST_DOTS, "{dots} dots");
    }
    image
}

/// Numbers that are the same at every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        (self.roll() % end as u64) as usize
    }
}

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

#[test]
fn excels_images_are_read() {
    for bytes in excels() {
        let image = read(&bytes).unwrap();
        assert_eq!(image.dimensions(), (160, 120));
        // The way zcel reads them gives the same.
        let original = Original(bytes.into());
        assert_eq!(original.dots(), Some(160 * 120));
        assert_eq!(original.pixels(), Some(image));
    }
}

#[test]
fn an_image_cut_short_anywhere_is_read_or_refused() {
    for bytes in excels() {
        let mut refused = 0;
        for end in 0..bytes.len() {
            refused += usize::from(read(&bytes[..end]).is_none());
        }
        // The last bytes of one fill it up to a whole word.
        assert!(refused > bytes.len() - 16, "{refused} of {}", bytes.len());
    }
}

#[test]
fn an_image_with_bytes_changed_is_read_or_refused() {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    for bytes in excels() {
        // Every bit of the head and of the directory, where the sizes and
        // the places are, alone.
        let heads = (0..160).chain(bytes.len() - 200..bytes.len());
        for at in heads {
            for bit in 0..8 {
                let mut changed = bytes.clone();
                changed[at] ^= 1 << bit;
                read(&changed);
            }
        }
        // Up to six bytes anywhere: a bit turned, any byte, none or all.
        for _ in 0..1500 {
            let mut changed = bytes.clone();
            for _ in 0..1 + dice.below(6) {
                let at = dice.below(changed.len());
                changed[at] = match dice.below(4) {
                    0 => dice.roll() as u8,
                    1 => [0, 0xff][dice.below(2)],
                    _ => changed[at] ^ (1 << dice.below(8)),
                };
            }
            read(&changed);
        }
    }
}

#[test]
fn bytes_of_nothing_are_refused() {
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    let excel = &excels()[0];
    let start = excel.windows(8).position(|w| w == b"WMPHOTO\0").unwrap();
    for round in 0..6000 {
        let mut noise = vec![0; dice.below(2048)];
        noise.fill_with(|| dice.roll() as u8);
        let bytes = match round % 4 {
            // A file's first bytes, then anything.
            0 => [&b"II\xbc\x01"[..], &noise].concat(),
            // A codestream of anything, in a file that is in order.
            1 => filed(&[&b"WMPHOTO\0"[..], &noise].concat(), &[]),
            // Excel's head, and anything for the image after it.
            2 => {
                let kept = start + 16 + dice.below(64);
                [&excel[..kept.min(excel.len())], &noise].concat()
            }
            // An image that is in order, in a file whose directory is not.
            _ => {
                let mut file = filed(&claim(16, 16, false, 16), &[]);
                let from = file.len() - 30;
                for byte in &mut file[from..] {
                    if dice.below(3) == 0 {
                        *byte = dice.roll() as u8;
                    }
                }
                file
            }
        };
        let image = read(&bytes);
        assert!(round % 4 == 3 || image.is_none(), "round {round}");
    }
}

/// A file of a hundred bytes can say its image is of any size. What the
/// reader then takes goes by what is said, so no more is believed than
/// [`JPEG_XR`] lets through, nor more blocks than the file has bits for.
///
/// Refusing one takes a few milliseconds, and working on the four thousand
/// million dots the first claims about a minute on an idle machine: the
/// limit is far from both, for a machine that is busy. A dot past the bounds
/// would be read sooner than that, and there the refusal itself tells.
#[test]
fn an_image_that_says_it_is_huge_is_refused_at_once() {
    let side = (MOST_DOTS as f64).sqrt() as u32;
    let huge = [
        claim(65_536, 65_536, false, 64),
        claim(u32::MAX, u32::MAX, true, 64),
        claim(u32::MAX, 1, false, 4096),
        claim(1, u32::MAX, true, 4096),
        // A dot more than there is room for, and bytes enough to be it.
        claim(side + 1, side + 1, true, 1 << 20),
        claim(side + 1, side + 1, false, 1 << 20),
        // Few dots, in blocks without number.
        claim(1, MOST_DOTS as u32, false, 1 << 20),
        // As many as there is room for, in a file too short to hold them.
        claim(side, side, true, 64),
    ];
    for codestream in huge {
        let alpha = (0xbcc2, 8);
        for file in [filed(&codestream, &[]), filed(&codestream, &[alpha])] {
            let started = Instant::now();
            assert_eq!(Original(file.clone().into()).dots(), None);
            assert!(read(&file).is_none());
            assert!(Original(file.into()).pixels().is_none());
            assert!(started.elapsed() < SOON, "{:?}", started.elapsed());
        }
    }
    // Places far outside the file.
    let small = claim(16, 16, false, 16);
    for entries in [
        [(0xbcc0, u32::MAX), (0xbcc1, u32::MAX)],
        [(0xbcc0, 9_000), (0xbcc1, 1)],
        [(0xbcc2, u32::MAX), (0xbcc3, u32::MAX)],
    ] {
        assert!(read(&filed(&small, &entries)).is_none(), "{entries:?}");
    }
    let mut far = filed(&small, &[]);
    far[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(read(&far).is_none());
}

/// What is believed is worked on, and the work goes by the dots: an image
/// of sixteen million that a file of a few thousand bytes holds is read in
/// the time one of a camera's is. Four bytes are kept for each sample
/// meanwhile, so the bounds are also those of the room taken.
#[test]
fn an_image_of_many_dots_takes_no_longer_than_its_dots() {
    let side = 4096;
    for colours in [false, true] {
        let file = filed(&claim(side, side, colours, 1 << 20), &[]);
        let image = read(&file).unwrap();
        assert_eq!(image.dimensions(), (side, side));
        let [r, g, b, a] = image.get_pixel(side - 1, side - 1).0;
        assert!(r == g && g == b && a == 255);
    }
    const { assert!(JPEG_XR.max_pixels <= super::super::MOST_DOTS) };
    const { assert!(JPEG_XR.max_work * 4 <= 1 << 30, "a gigabyte of samples") };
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
