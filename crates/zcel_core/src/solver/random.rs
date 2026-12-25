//! Numbers at random for the engines that try things: a small generator
//! (splitmix64), so that a seed gives the same search every time.

pub(super) struct Random(u64);

impl Random {
    /// Seed 0 asks for a search of its own each time, as Excel's does.
    pub fn new(seed: u32) -> Self {
        if seed != 0 {
            return Self(u64::from(seed));
        }
        let mut bytes = [0; 8];
        // Without the system's randomness any fixed start will do.
        if getrandom::getrandom(&mut bytes).is_err() {
            return Self(0x9e37_79b9);
        }
        Self(u64::from_le_bytes(bytes))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 up to but not 1.
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    /// One of `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n.saturating_sub(1))
    }

    /// About 0, most within 1 (a sum of twelve, near enough normal).
    pub fn bell(&mut self) -> f64 {
        (0..12).map(|_| self.unit()).sum::<f64>() - 6.
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}
