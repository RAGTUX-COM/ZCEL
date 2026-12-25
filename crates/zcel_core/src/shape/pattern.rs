//! The patterns DrawingML names, as tiles of eight by eight dots. The
//! standard gives only their names; the tiles are zcel's own, made to look
//! like what the names say.

/// The rows of the tile of the pattern called `name`, the high bit at the
/// left. An unknown name is a half tone.
pub fn tile(name: &str) -> [u8; 8] {
    // Shades set as many of the 64 dots as they say, spread evenly.
    if let Some(share) = name.strip_prefix("pct").and_then(|n| n.parse::<u32>().ok()) {
        let share = share.min(100);
        return dots(|x, y| {
            let (mut rank, mut bit) = (0, 16);
            let (mut a, b) = (x ^ y, y);
            let mut c = b;
            while bit > 0 {
                rank += (2 * (a & 1) + (c & 1)) * bit;
                (a, c) = (a >> 1, c >> 1);
                bit /= 4;
            }
            rank * 100 < share * 64
        });
    }
    match name {
        "horz" => dots(|_, y| y == 0),
        "vert" => dots(|x, _| x == 0),
        "ltHorz" => dots(|_, y| y % 4 == 0),
        "ltVert" => dots(|x, _| x % 4 == 0),
        "dkHorz" => dots(|_, y| y % 4 < 2),
        "dkVert" => dots(|x, _| x % 4 < 2),
        "narHorz" => dots(|_, y| y % 2 == 0),
        "narVert" => dots(|x, _| x % 2 == 0),
        "dashHorz" => dots(|x, y| (y == 0 && x < 4) || (y == 4 && x >= 4)),
        "dashVert" => dots(|x, y| (x == 0 && y < 4) || (x == 4 && y >= 4)),
        "cross" | "lgGrid" => dots(|x, y| x == 0 || y == 0),
        "smGrid" => dots(|x, y| x % 4 == 0 || y % 4 == 0),
        "dotGrid" => dots(|x, y| (x == 0 && y % 2 == 0) || (y == 0 && x % 2 == 0)),
        "dnDiag" => dots(|x, y| x == y),
        "upDiag" => dots(|x, y| x + y == 7),
        "ltDnDiag" => dots(|x, y| (x + 8 - y) % 4 == 0),
        "ltUpDiag" => dots(|x, y| (x + y) % 4 == 3),
        "dkDnDiag" => dots(|x, y| (x + 8 - y) % 4 < 2),
        "dkUpDiag" => dots(|x, y| (x + y) % 4 > 1),
        "wdDnDiag" => dots(|x, y| (x + 8 - y) % 8 < 3),
        "wdUpDiag" => dots(|x, y| (x + y) % 8 > 4),
        "dashDnDiag" => dots(|x, y| (2..6).contains(&y) && (x + 8 - y) % 4 == 0),
        "dashUpDiag" => dots(|x, y| (2..6).contains(&y) && (x + y) % 4 == 3),
        "diagCross" => dots(|x, y| x == y || x + y == 8),
        "smCheck" => dots(|x, y| (x / 2 + y / 2) % 2 == 0),
        "lgCheck" => dots(|x, y| (x / 4 + y / 4) % 2 == 0),
        "horzBrick" => dots(|x, y| y % 4 == 3 || x == if y < 4 { 0 } else { 4 }),
        "diagBrick" => dots(|x, y| x + y == 7 || (y >= 4 && x == y)),
        "solidDmnd" => dots(|x, y| x.abs_diff(4) + y.abs_diff(4) < 4),
        "openDmnd" => dots(|x, y| x.abs_diff(4) + y.abs_diff(4) == 4),
        "dotDmnd" => dots(|x, y| x % 2 == 0 && x.abs_diff(4) + y.abs_diff(4) == 4),
        "trellis" => dots(|x, y| y % 2 == 0 || (x + y) % 4 / 2 == 0),
        "zigZag" => dots(|x, y| y % 4 == if x < 4 { x } else { 7 - x }),
        "wave" => dots(|x, y| y % 4 == [2, 1, 1, 2, 3, 3, 3, 2][x as usize]),
        "plaid" => dots(|x, y| if y < 4 { (x + y) % 2 == 0 } else { x < 4 }),
        "sphere" => [0x77, 0x98, 0xf8, 0xf8, 0x77, 0x89, 0x8f, 0x8f],
        "weave" => [0x88, 0x54, 0x22, 0x45, 0x88, 0x14, 0x22, 0x51],
        "divot" => [0x00, 0x10, 0x08, 0x10, 0x00, 0x01, 0x80, 0x01],
        "shingle" => [0x03, 0x84, 0x48, 0x30, 0x0c, 0x02, 0x01, 0x01],
        "smConfetti" => [0x80, 0x08, 0x40, 0x02, 0x10, 0x01, 0x20, 0x04],
        "lgConfetti" => [0xb1, 0x30, 0x03, 0x1b, 0xd8, 0xc0, 0x0c, 0x8d],
        _ => dots(|x, y| (x + y) % 2 == 0),
    }
}

fn dots(set: impl Fn(u32, u32) -> bool) -> [u8; 8] {
    std::array::from_fn(|y| {
        (0..8).fold(0, |row, x| row | (u8::from(set(x, y as u32)) * (0x80 >> x)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shades_set_as_many_dots_as_they_say() {
        for share in [5, 10, 20, 25, 30, 40, 50, 60, 70, 75, 80, 90] {
            let set: u32 = tile(&format!("pct{share}"))
                .iter()
                .map(|r| r.count_ones())
                .sum();
            assert!(set.abs_diff(share * 64 / 100) <= 1, "{share}: {set}");
        }
        assert_eq!(tile("horz"), [0xff, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(tile("dnDiag")[1], 0x40);
    }

    #[test]
    fn a_shade_of_more_than_all_is_all() {
        assert_eq!(tile("pct4294967295"), [0xff; 8]);
    }
}
