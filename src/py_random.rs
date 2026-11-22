//! Bit-compatible port of CPython's `random.Random(int_seed)` generator.
//!
//! Keystone's particle spawn and `noise` texture preset are pinned against
//! Python's Mersenne Twister, not SplitMix64, so they need this generator to
//! reproduce the reference streams exactly.

use crate::error::{KeystoneError, Result};

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908_b0df;
const UPPER_MASK: u32 = 0x8000_0000;
const LOWER_MASK: u32 = 0x7fff_ffff;

/// A CPython-compatible seeded Mersenne Twister.
pub struct PyRandom {
    mt: [u32; N],
    index: usize,
}

impl PyRandom {
    pub fn new(seed: u64) -> Self {
        let mut random = Self { mt: [0u32; N], index: N };
        let low = (seed & 0xffff_ffff) as u32;
        let high = (seed >> 32) as u32;
        let key: &[u32] = if high == 0 { &[low] } else { &[low, high] };
        random.init_by_array(key);
        random
    }

    pub fn from_i64(seed: i64) -> Self {
        Self::new(seed.unsigned_abs())
    }

    fn init_genrand(&mut self, seed: u32) {
        self.mt[0] = seed;
        for i in 1..N {
            self.mt[i] = 1812433253u32.wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.index = N;
    }

    fn init_by_array(&mut self, key: &[u32]) {
        self.init_genrand(19650218);
        let (mut i, mut j) = (1usize, 0usize);
        let mut count = N.max(key.len());
        while count > 0 {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1664525u32)))
                .wrapping_add(key[j]).wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N { self.mt[0] = self.mt[N - 1]; i = 1; }
            if j >= key.len() { j = 0; }
            count -= 1;
        }
        count = N - 1;
        while count > 0 {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1566083941u32)))
                .wrapping_sub(i as u32);
            i += 1;
            if i >= N { self.mt[0] = self.mt[N - 1]; i = 1; }
            count -= 1;
        }
        self.mt[0] = 0x8000_0000;
    }

    fn genrand_u32(&mut self) -> u32 {
        if self.index >= N {
            for i in 0..(N - M) {
                let y = (self.mt[i] & UPPER_MASK) | (self.mt[i + 1] & LOWER_MASK);
                self.mt[i] = self.mt[i + M] ^ (y >> 1) ^ if y & 1 != 0 { MATRIX_A } else { 0 };
            }
            for i in (N - M)..(N - 1) {
                let y = (self.mt[i] & UPPER_MASK) | (self.mt[i + 1] & LOWER_MASK);
                self.mt[i] = self.mt[i + M - N] ^ (y >> 1) ^ if y & 1 != 0 { MATRIX_A } else { 0 };
            }
            let y = (self.mt[N - 1] & UPPER_MASK) | (self.mt[0] & LOWER_MASK);
            self.mt[N - 1] = self.mt[M - 1] ^ (y >> 1) ^ if y & 1 != 0 { MATRIX_A } else { 0 };
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// CPython `random()`: 53 random bits mapped to `[0, 1)`.
    pub fn random(&mut self) -> f64 {
        let a = (self.genrand_u32() >> 5) as u64;
        let b = (self.genrand_u32() >> 6) as u64;
        (a * 67_108_864 + b) as f64 / 9007199254740992.0
    }

    /// CPython `uniform(low, high)`.
    pub fn uniform(&mut self, low: f64, high: f64) -> Result<f64> {
        if !low.is_finite() || !high.is_finite() {
            return Err(KeystoneError::invalid("random bounds must be finite"));
        }
        Ok(low + (high - low) * self.random())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_cpython_reference_streams() {
        // Values produced by `random.Random(seed).random()` in CPython.
        let mut random = PyRandom::new(0);
        assert_eq!(random.random(), 0.8444218515250481);
        assert_eq!(random.random(), 0.7579544029403025);
        assert_eq!(random.random(), 0.420571580830845);

        let mut random = PyRandom::new(12345);
        assert_eq!(random.random(), 0.41661987254534116);
        assert_eq!(random.random(), 0.010169169457068361);

        let mut random = PyRandom::new(7);
        assert_eq!(random.uniform(-0.5, 0.5).unwrap(), -0.17616723516683763);
    }
}
