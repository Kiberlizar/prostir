//! The tests' one random generator: a 64-bit linear congruential generator (Knuth's
//! MMIX constants), seeded by each test, so a failing case comes back the same and the
//! results pinned on a seed stay. Each test draws what it needs from [`Rng::next`] or
//! [`Rng::unit`].

/// The same numbers for the same seed, every run.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    /// The next state, all 64 bits, for a test that takes its own bits from it.
    pub(crate) fn step(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    /// The next 31 bits.
    pub(crate) fn next(&mut self) -> u64 {
        self.step() >> 33
    }

    /// 0 to 1, from the next 24 bits.
    pub(crate) fn unit(&mut self) -> f32 {
        ((self.step() >> 40) as f32) / (1u64 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers the tests' pinned results were made with.
    #[test]
    fn the_same_numbers_as_ever() {
        let mut rng = Rng(7);
        let drawn: Vec<u64> = (0..4).map(|_| rng.next()).collect();
        assert_eq!(drawn, [1059165278, 2052263231, 1946856753, 585718673]);
        let mut rng = Rng(42);
        let drawn: Vec<f32> = (0..3).map(|_| rng.unit()).collect();
        let want = [9533322u32, 3782648, 6926277].map(|n| n as f32 / (1u32 << 24) as f32);
        assert_eq!(drawn, want);
    }
}
