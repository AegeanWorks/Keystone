//! Deterministic sparse numeric snapshot deltas.
//!
//! Deltas use their own packet type and exact little-endian f64 values. The
//! compressor falls back to a full snapshot whenever sparse encoding is not
//! smaller, so bandwidth savings never change state semantics.

use super::replication::{Snapshot, MAX_SNAPSHOT_VALUES};
use super::{Packet, MAX_PAYLOAD_BYTES};
use crate::error::{KeystoneError, Result};

const MAGIC: &[u8; 4] = b"KSD1";
const HEADER_BYTES: usize = 12;
const ENTRY_BYTES: usize = 10;

/// Sparse changes relative to one retained base snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotDelta {
    pub base_tick: u32,
    pub value_count: usize,
    pub changes: Vec<(u16, f64)>,
}

impl SnapshotDelta {
    pub fn new(base_tick: u32, value_count: usize, changes: Vec<(u16, f64)>) -> Result<Self> {
        if value_count > MAX_SNAPSHOT_VALUES {
            return Err(KeystoneError::invalid("snapshot delta value count is invalid"));
        }
        let mut previous = None;
        for (index, value) in &changes {
            if *index as usize >= value_count || !value.is_finite() {
                return Err(KeystoneError::invalid("snapshot delta entry is invalid"));
            }
            if previous.is_some_and(|last| *index <= last) {
                return Err(KeystoneError::invalid("snapshot delta indices must be unique and sorted"));
            }
            previous = Some(*index);
        }
        Ok(Self { base_tick, value_count, changes })
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let validated = Self::new(self.base_tick, self.value_count, self.changes.clone())?;
        let len = HEADER_BYTES + validated.changes.len() * ENTRY_BYTES;
        if len > MAX_PAYLOAD_BYTES {
            return Err(KeystoneError::invalid("snapshot delta exceeds the payload limit"));
        }
        let mut payload = Vec::with_capacity(len);
        payload.extend_from_slice(MAGIC);
        payload.extend_from_slice(&validated.base_tick.to_le_bytes());
        payload.extend_from_slice(&(validated.value_count as u16).to_le_bytes());
        payload.extend_from_slice(&(validated.changes.len() as u16).to_le_bytes());
        for (index, value) in validated.changes {
            payload.extend_from_slice(&index.to_le_bytes());
            payload.extend_from_slice(&value.to_le_bytes());
        }
        Ok(payload)
    }

    pub fn decode(payload: &[u8]) -> Result<Self> {
        if payload.len() < HEADER_BYTES || payload.len() > MAX_PAYLOAD_BYTES {
            return Err(KeystoneError::invalid("snapshot delta payload length is invalid"));
        }
        if &payload[..4] != MAGIC {
            return Err(KeystoneError::invalid("snapshot delta magic is invalid"));
        }
        let base_tick = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
        let value_count = u16::from_le_bytes([payload[8], payload[9]]) as usize;
        let change_count = u16::from_le_bytes([payload[10], payload[11]]) as usize;
        if value_count > MAX_SNAPSHOT_VALUES
            || HEADER_BYTES + change_count * ENTRY_BYTES != payload.len()
        {
            return Err(KeystoneError::invalid("snapshot delta header is invalid"));
        }
        let mut changes = Vec::with_capacity(change_count);
        for entry in payload[HEADER_BYTES..].chunks_exact(ENTRY_BYTES) {
            let index = u16::from_le_bytes([entry[0], entry[1]]);
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&entry[2..]);
            changes.push((index, f64::from_le_bytes(bytes)));
        }
        Self::new(base_tick, value_count, changes)
    }

    pub fn apply(&self, base: &Snapshot, tick: u32) -> Result<Snapshot> {
        if base.tick != self.base_tick {
            return Err(KeystoneError::invalid("snapshot delta base tick does not match"));
        }
        if base.values.len() != self.value_count {
            return Err(KeystoneError::invalid("snapshot delta base shape does not match"));
        }
        if tick <= self.base_tick {
            return Err(KeystoneError::invalid("snapshot delta must advance the tick"));
        }
        let validated = Self::new(self.base_tick, self.value_count, self.changes.clone())?;
        let mut values = base.values.clone();
        for (index, value) in validated.changes {
            values[index as usize] = value;
        }
        Snapshot::new(tick, values)
    }
}

/// Stateful compressor that emits full snapshots until a sparse delta is smaller.
#[derive(Debug, Clone, Default)]
pub struct SnapshotCompressor {
    baseline: Option<Snapshot>,
}

impl SnapshotCompressor {
    pub fn new() -> Self {
        Self { baseline: None }
    }

    pub fn compress(&mut self, snapshot: Snapshot) -> Result<Packet> {
        let full_payload = snapshot.encode()?;
        if let Some(base) = &self.baseline {
            if snapshot.tick <= base.tick {
                return Err(KeystoneError::invalid("snapshot compressor requires increasing ticks"));
            }
            if base.values.len() == snapshot.values.len() {
                let changes = base.values.iter().zip(&snapshot.values)
                    .enumerate()
                    .filter(|(_, (before, after))| before.to_bits() != after.to_bits())
                    .map(|(index, (_, after))| (index as u16, *after))
                    .collect::<Vec<_>>();
                let delta = SnapshotDelta::new(base.tick, base.values.len(), changes)?;
                if let Ok(payload) = delta.encode() {
                    if payload.len() < full_payload.len() {
                        self.baseline = Some(snapshot.clone());
                        return Ok(Packet::SnapshotDelta { tick: snapshot.tick, payload });
                    }
                }
            }
        }
        self.baseline = Some(snapshot.clone());
        Ok(Packet::Snapshot { tick: snapshot.tick, payload: full_payload })
    }
}
