//! Deterministic HMAC-SHA256 packet authentication and replay protection.
//!
//! Authentication is an optional wrapper around existing framed [`Packet`]s.
//! The CRC protocol remains unchanged for unauthenticated traffic.

use super::{Packet, MAX_PACKET_BYTES};
use crate::error::{KeystoneError, Result};
use std::collections::BTreeSet;
use std::net::SocketAddr;

pub const MAX_REPLAY_WINDOW: u64 = 64;

const MAGIC: &[u8; 4] = b"KNA1";
const HEADER_BYTES: usize = 56;
const TAG_BYTES: usize = 32;
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5,
    0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
    0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
    0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut message = data.to_vec();
    let bit_length = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());

    let mut state = [
        0x6a09e667u32, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    for chunk in message.chunks_exact(64) {
        let mut words = [0u32; 64];
        for (index, word) in words[..16].iter_mut().enumerate() {
            let offset = index * 4;
            *word = u32::from_be_bytes([
                chunk[offset], chunk[offset + 1], chunk[offset + 2], chunk[offset + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = words[index - 15].rotate_right(7)
                ^ words[index - 15].rotate_right(18)
                ^ (words[index - 15] >> 3);
            let s1 = words[index - 2].rotate_right(17)
                ^ words[index - 2].rotate_right(19)
                ^ (words[index - 2] >> 10);
            words[index] = words[index - 16].wrapping_add(s0)
                .wrapping_add(words[index - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) =
            (state[0], state[1], state[2], state[3], state[4], state[5], state[6], state[7]);
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ ((!e) & g);
            let temporary1 = h.wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(K[index])
                .wrapping_add(words[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temporary2 = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temporary1);
            d = c;
            c = b;
            b = a;
            a = temporary1.wrapping_add(temporary2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut digest = [0u8; 32];
    for (index, word) in state.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

/// HMAC-SHA256 over arbitrary bytes, returned as a 32-byte tag.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let shortened = if key.len() > 64 { sha256(key).to_vec() } else { key.to_vec() };
    let mut block = [0u8; 64];
    block[..shortened.len()].copy_from_slice(&shortened);
    let mut inner_pad = [0x36u8; 64];
    let mut outer_pad = [0x5cu8; 64];
    for index in 0..64 {
        inner_pad[index] ^= block[index];
        outer_pad[index] ^= block[index];
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&inner_pad);
    inner.extend_from_slice(data);
    let inner_digest = sha256(&inner);
    let mut outer = Vec::with_capacity(96);
    outer.extend_from_slice(&outer_pad);
    outer.extend_from_slice(&inner_digest);
    sha256(&outer)
}

fn equal_tags(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

/// Stateful signer/verifier with a bounded replay window.
#[derive(Debug, Clone)]
pub struct PacketAuth {
    key_id: u64,
    key: [u8; 32],
    sequence: u64,
    seen: BTreeSet<u64>,
    highest: Option<u64>,
}

impl PacketAuth {
    pub fn new(key_id: u64, key: [u8; 32]) -> Result<Self> {
        Ok(Self {
            key_id,
            key,
            sequence: 0,
            seen: BTreeSet::new(),
            highest: None,
        })
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn seen_len(&self) -> usize {
        self.seen.len()
    }

    pub fn seal(&mut self, packet: &Packet) -> Result<Vec<u8>> {
        let inner = packet.encode()?;
        if HEADER_BYTES + inner.len() + TAG_BYTES > MAX_PACKET_BYTES {
            return Err(KeystoneError::invalid("authenticated packet exceeds the datagram limit"));
        }
        let sequence = self.sequence;
        let next = sequence.checked_add(1)
            .ok_or_else(|| KeystoneError::state("packet authentication sequence exhausted"))?;
        let mut signed = Vec::with_capacity(HEADER_BYTES - TAG_BYTES + inner.len());
        signed.extend_from_slice(MAGIC);
        signed.extend_from_slice(&self.key_id.to_le_bytes());
        signed.extend_from_slice(&sequence.to_le_bytes());
        signed.extend_from_slice(&(inner.len() as u32).to_le_bytes());
        signed.extend_from_slice(&inner);
        let tag = hmac_sha256(&self.key, &signed);
        signed.extend_from_slice(&tag);
        self.sequence = next;
        Ok(signed)
    }

    pub fn open(&mut self, frame: &[u8]) -> Result<Packet> {
        if frame.len() < HEADER_BYTES || frame.len() > MAX_PACKET_BYTES {
            return Err(KeystoneError::invalid("authenticated frame length is invalid"));
        }
        if &frame[..4] != MAGIC {
            return Err(KeystoneError::invalid("authenticated frame magic is invalid"));
        }
        let key_id = u64::from_le_bytes(frame[4..12].try_into().unwrap_or_default());
        if key_id != self.key_id {
            return Err(KeystoneError::invalid("authenticated frame key id is unknown"));
        }
        let sequence = u64::from_le_bytes(frame[12..20].try_into().unwrap_or_default());
        let inner_len = u32::from_le_bytes(frame[20..24].try_into().unwrap_or_default()) as usize;
        if HEADER_BYTES + inner_len != frame.len() {
            return Err(KeystoneError::invalid("authenticated frame body length is invalid"));
        }
        let expected = hmac_sha256(&self.key, &frame[..frame.len() - TAG_BYTES]);
        if !equal_tags(&expected, &frame[frame.len() - TAG_BYTES..]) {
            return Err(KeystoneError::invalid("authenticated frame tag is invalid"));
        }
        if self.seen.contains(&sequence) {
            return Err(KeystoneError::invalid("authenticated frame sequence was replayed"));
        }
        if self.highest.is_some_and(|highest| highest.saturating_sub(sequence) >= MAX_REPLAY_WINDOW) {
            return Err(KeystoneError::invalid("authenticated frame sequence is too old"));
        }
        self.highest = Some(self.highest.map_or(sequence, |highest| highest.max(sequence)));
        self.seen.insert(sequence);
        self.seen.retain(|value| self.highest.is_some_and(|highest| highest.saturating_sub(*value) < MAX_REPLAY_WINDOW));
        Packet::decode(&frame[HEADER_BYTES - TAG_BYTES..HEADER_BYTES - TAG_BYTES + inner_len])
    }
}

/// Nonblocking UDP transport carrying HMAC-authenticated packets.
pub struct AuthenticatedUdpTransport {
    transport: super::UdpTransport,
    auth: PacketAuth,
}

impl AuthenticatedUdpTransport {
    pub fn new(address: &str, key_id: u64, key: [u8; 32]) -> Result<Self> {
        Ok(Self {
            transport: super::UdpTransport::bind(address)?,
            auth: PacketAuth::new(key_id, key)?,
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.transport.local_addr()
    }

    pub fn send_to(&mut self, address: SocketAddr, packet: &Packet) -> Result<usize> {
        let frame = self.auth.seal(packet)?;
        self.transport.send_bytes(address, &frame)
    }

    pub fn recv_from(&mut self) -> Result<Option<(SocketAddr, Packet)>> {
        let Some((address, bytes)) = self.transport.recv_bytes()? else { return Ok(None); };
        Ok(Some((address, self.auth.open(&bytes)?)))
    }
}
