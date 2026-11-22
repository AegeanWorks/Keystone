//! Deterministic random streams (port of `keystone.rng`).
//!
//! SplitMix64 gives byte-for-byte reproducible sequences across platforms.
//! `fork(label)` mixes a SHA-256 digest of the label into a fresh seed so
//! independent systems do not share one global draw order.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const MASK64: u64 = u64::MAX;
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const MIX_A: u64 = 0xBF58_476D_1CE4_E5B9;
const MIX_B: u64 = 0x94D0_49BB_1331_11EB;
const INV_2_53: f64 = 1.0 / 9007199254740992.0; // 2^-53

/// A JSON-safe snapshot of a stream's seed and current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RandomStreamState {
    pub seed: u64,
    pub state: u64,
}

impl RandomStreamState {
    pub fn to_json(self) -> Value {
        json!({ "schema": 1, "seed": self.seed, "state": self.state })
    }
}

/// One deterministic SplitMix64 stream.
#[derive(Debug, Clone)]
pub struct RandomStream {
    seed: u64,
    state: u64,
}

impl RandomStream {
    pub fn new(seed: u64) -> Self {
        Self { seed, state: seed }
    }

    pub fn from_snapshot(data: &Value) -> Result<Self> {
        let obj = data.as_object().ok_or_else(|| {
            KeystoneError::invalid("random stream snapshot must be a mapping")
        })?;
        let allowed = ["schema", "seed", "state"];
        if let Some(name) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(KeystoneError::invalid(format!(
                "random stream snapshot has unknown fields: {name}"
            )));
        }
        let schema = match obj.get("schema") {
            None => 1,
            Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
                KeystoneError::invalid("unsupported random stream snapshot schema")
            })?,
            _ => return Err(KeystoneError::invalid("unsupported random stream snapshot schema")),
        };
        if schema != 1 {
            return Err(KeystoneError::invalid("unsupported random stream snapshot schema"));
        }
        let read_u64 = |key: &str| -> Result<u64> {
            match obj.get(key) {
                None => Ok(0),
                Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
                    KeystoneError::invalid(format!("random stream snapshot {key} must be an integer"))
                }),
                _ => Err(KeystoneError::invalid(format!(
                    "random stream snapshot {key} must be an integer"
                ))),
            }
        };
        let seed = read_u64("seed")?;
        let state = read_u64("state")?;
        let mut stream = Self::new(seed);
        stream.state = state;
        Ok(stream)
    }

    pub fn snapshot(&self) -> RandomStreamState {
        RandomStreamState { seed: self.seed, state: self.state }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GAMMA) & MASK64;
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(MIX_A) & MASK64;
        value = (value ^ (value >> 27)).wrapping_mul(MIX_B) & MASK64;
        (value ^ (value >> 31)) & MASK64
    }

    /// A float in `[0, 1)` built from the top 53 bits.
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * INV_2_53
    }

    /// A float in `[low, high]` (reversed bounds are rejected).
    pub fn uniform(&mut self, low: f64, high: f64) -> Result<f64> {
        if !low.is_finite() || !high.is_finite() {
            return Err(KeystoneError::invalid("uniform bounds must be finite"));
        }
        if low > high {
            return Err(KeystoneError::invalid("uniform low must not exceed high"));
        }
        Ok(low + (high - low) * self.random())
    }

    /// An integer in `[low, high]` without modulo bias.
    pub fn randint(&mut self, low: i64, high: i64) -> Result<i64> {
        if low > high {
            return Err(KeystoneError::invalid("randint low must not exceed high"));
        }
        let span = (high as i128) - (low as i128) + 1;
        let range = 1u128 << 64;
        let limit = range - (range % span as u128);
        loop {
            let draw = self.next_u64() as u128;
            if draw < limit {
                return Ok(low + (draw % span as u128) as i64);
            }
        }
    }

    pub fn choice<T: Clone>(&mut self, items: &[T]) -> Result<T> {
        if items.is_empty() {
            return Err(KeystoneError::invalid("choice needs a non-empty sequence"));
        }
        let index = self.randint(0, items.len() as i64 - 1)? as usize;
        Ok(items[index].clone())
    }

    /// Fisher-Yates permutation that leaves the input untouched.
    pub fn shuffled<T: Clone>(&mut self, items: &[T]) -> Result<Vec<T>> {
        let mut result = items.to_vec();
        if result.len() < 2 {
            return Ok(result);
        }
        for index in (1..result.len()).rev() {
            let swap = self.randint(0, index as i64)? as usize;
            result.swap(index, swap);
        }
        Ok(result)
    }

    /// Derive a labelled child stream, consuming one draw from this stream.
    pub fn fork(&mut self, label: &str) -> Result<Self> {
        if label.trim().is_empty() {
            return Err(KeystoneError::invalid(
                "random stream fork label must be a non-blank string",
            ));
        }
        let digest = sha256(label.as_bytes());
        let mut mixed = 0u64;
        for (i, byte) in digest.iter().take(8).enumerate() {
            mixed |= (*byte as u64) << (8 * i);
        }
        Ok(Self::new(self.next_u64() ^ mixed))
    }
}

/// Compact, dependency-free SHA-256 used for `fork` label hashing and traces.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
        let (mut e, mut f, mut g, mut hh) = (h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e); h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g); h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_reference_vector() {
        let digest = sha256(b"abc");
        assert_eq!(
            format!("{}", digest.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn splitmix64_first_outputs_match_reference() {
        let mut s = RandomStream::new(0);
        assert_eq!(s.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(s.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        let mut s = RandomStream::new(1);
        assert_eq!(s.next_u64(), 0x910A_2DEC_8902_5CC1);
    }

    #[test]
    fn snapshot_restore_and_fork_are_deterministic() {
        let mut s = RandomStream::new(42);
        s.next_u64();
        let snap = s.snapshot();
        let expected: Vec<u64> = (0..5).map(|_| s.next_u64()).collect();
        let mut restored = RandomStream::from_snapshot(&snap.to_json()).unwrap();
        let actual: Vec<u64> = (0..5).map(|_| restored.next_u64()).collect();
        assert_eq!(actual, expected);

        let mut a = RandomStream::new(7);
        let mut b = RandomStream::new(7);
        let fa = a.fork("enemies").unwrap();
        let fb = b.fork("enemies").unwrap();
        assert_eq!(fa.snapshot().seed, fb.snapshot().seed);
        assert_ne!(fa.snapshot().seed, RandomStream::new(7).fork("loot").unwrap().snapshot().seed);
    }

    #[test]
    fn uniform_randint_choice_and_shuffle() {
        let mut s = RandomStream::new(99);
        for _ in 0..100 {
            let v = s.random();
            assert!((0.0..1.0).contains(&v));
        }
        assert!(s.uniform(2.0, 2.0).unwrap() == 2.0);
        assert!(s.uniform(3.0, 2.0).is_err());
        for _ in 0..100 {
            let n = s.randint(-3, 4).unwrap();
            assert!((-3..=4).contains(&n));
        }
        assert_eq!(s.choice(&[1, 2, 3]).unwrap() <= 3, true);
        assert!(s.choice::<i32>(&[]).is_err());
        let items = [1, 2, 3, 4, 5];
        let mut t = RandomStream::new(5);
        let shuffled = t.shuffled(&items).unwrap();
        assert_eq!(shuffled.len(), items.len());
        let mut sorted = shuffled.clone();
        sorted.sort();
        assert_eq!(sorted, items);
    }
}
