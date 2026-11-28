//! Bounded authoritative snapshots, deterministic interpolation and delivery.
//!
//! Snapshots carry finite numeric state inside the existing [`Packet::Snapshot`]
//! payload. Servers publish strictly increasing ticks; clients may receive them
//! out of order and interpolate adjacent retained samples without wall-clock
//! state. Delivery tracking is independent per client and expires with history.

use super::delta::{SnapshotCompressor, SnapshotDelta};
use super::interest::{InterestManager, InterestPolicy};
use super::{Packet, MAX_CLIENTS, MAX_PAYLOAD_BYTES};
use crate::error::{KeystoneError, Result};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SNAPSHOT_HISTORY: usize = 120;
pub const MAX_SNAPSHOT_VALUES: usize = MAX_PAYLOAD_BYTES / 8;

/// One deterministic numeric world-state sample.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub tick: u32,
    pub values: Vec<f64>,
}

impl Snapshot {
    pub fn new(tick: u32, values: Vec<f64>) -> Result<Self> {
        let snapshot = Self { tick, values };
        snapshot.validate()?;
        Ok(snapshot)
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut payload = Vec::with_capacity(self.values.len() * 8);
        for value in &self.values {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        Ok(payload)
    }

    pub fn decode(tick: u32, payload: &[u8]) -> Result<Self> {
        if payload.len() % 8 != 0 || payload.len() > MAX_PAYLOAD_BYTES {
            return Err(KeystoneError::invalid("snapshot payload length is invalid"));
        }
        let values = payload.chunks_exact(8)
            .map(|bytes| {
                let mut value = [0u8; 8];
                value.copy_from_slice(bytes);
                f64::from_le_bytes(value)
            })
            .collect();
        Self::new(tick, values)
    }

    pub fn into_packet(self) -> Result<Packet> {
        Ok(Packet::Snapshot { tick: self.tick, payload: self.encode()? })
    }

    fn validate(&self) -> Result<()> {
        if self.values.len() > MAX_SNAPSHOT_VALUES {
            return Err(KeystoneError::invalid("snapshot exceeds the numeric state limit"));
        }
        if self.values.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("snapshot values must be finite"));
        }
        Ok(())
    }
}

/// A bounded, tick-ordered history that accepts out-of-order insertion.
#[derive(Debug, Clone)]
pub struct SnapshotHistory {
    capacity: usize,
    snapshots: BTreeMap<u32, Snapshot>,
}

impl SnapshotHistory {
    pub fn new(capacity: usize) -> Result<Self> {
        if capacity == 0 || capacity > MAX_SNAPSHOT_HISTORY {
            return Err(KeystoneError::invalid("snapshot history capacity is invalid"));
        }
        Ok(Self { capacity, snapshots: BTreeMap::new() })
    }

    pub fn insert(&mut self, snapshot: Snapshot) -> Result<bool> {
        snapshot.validate()?;
        if let Some(existing) = self.snapshots.get(&snapshot.tick) {
            return if existing == &snapshot {
                Ok(false)
            } else {
                Err(KeystoneError::invalid("conflicting snapshot for an already retained tick"))
            };
        }
        if self.snapshots.len() == self.capacity {
            let oldest = self.snapshots.keys().next().copied()
                .ok_or_else(|| KeystoneError::state("snapshot history frontier is missing"))?;
            if snapshot.tick < oldest {
                return Err(KeystoneError::invalid("snapshot is older than the retained history"));
            }
        }
        self.snapshots.insert(snapshot.tick, snapshot);
        while self.snapshots.len() > self.capacity {
            self.snapshots.pop_first();
        }
        Ok(true)
    }

    pub fn get(&self, tick: u32) -> Option<&Snapshot> {
        self.snapshots.get(&tick)
    }

    pub fn interpolate(&self, tick: u32, alpha: f64) -> Result<Option<Snapshot>> {
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            return Err(KeystoneError::invalid("snapshot interpolation alpha is invalid"));
        }
        let Some(first) = self.get(tick) else { return Ok(None); };
        if alpha == 0.0 {
            return Ok(Some(first.clone()));
        }
        let Some(next_tick) = tick.checked_add(1) else { return Ok(None); };
        let Some(second) = self.get(next_tick) else { return Ok(None); };
        if alpha == 1.0 {
            return Ok(Some(second.clone()));
        }
        if first.values.len() != second.values.len() {
            return Err(KeystoneError::invalid("snapshot interpolation state shapes differ"));
        }
        let values = first.values.iter().zip(&second.values)
            .map(|(start, end)| start + (end - start) * alpha)
            .collect::<Vec<_>>();
        if values.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("snapshot interpolation produced non-finite state"));
        }
        Ok(Some(Snapshot { tick, values }))
    }

}

/// Client-side packet ingestion and interpolation over retained snapshots.
#[derive(Debug, Clone)]
pub struct SnapshotClient {
    history: SnapshotHistory,
}

impl SnapshotClient {
    pub fn new(capacity: usize) -> Result<Self> {
        Ok(Self { history: SnapshotHistory::new(capacity)? })
    }

    pub fn receive(&mut self, packet: &Packet) -> Result<bool> {
        match packet {
            Packet::Snapshot { tick, payload } => {
                self.history.insert(Snapshot::decode(*tick, payload)?)
            }
            Packet::SnapshotDelta { tick, payload } => {
                let delta = SnapshotDelta::decode(payload)?;
                let base = self.history.get(delta.base_tick)
                    .ok_or_else(|| KeystoneError::invalid("snapshot delta base is not retained"))?;
                self.history.insert(delta.apply(base, *tick)?)
            }
            _ => Err(KeystoneError::invalid("snapshot client received a non-snapshot packet")),
        }
    }

    pub fn interpolate(&self, tick: u32, alpha: f64) -> Result<Option<Snapshot>> {
        self.history.interpolate(tick, alpha)
    }

    pub fn get(&self, tick: u32) -> Option<&Snapshot> {
        self.history.get(tick)
    }

    /// Return missing ticks in an inclusive range within the retained horizon.
    pub fn missing_ticks(&self, start: u32, end: u32) -> Result<Vec<u32>> {
        if start > end {
            return Ok(Vec::new());
        }
        let span = end as u64 - start as u64 + 1;
        if span > self.history.capacity as u64 {
            return Err(KeystoneError::invalid("snapshot gap check exceeds the retained history"));
        }
        Ok((start..=end).filter(|tick| self.history.get(*tick).is_none()).collect())
    }
}

#[derive(Debug, Clone, Default)]
struct ClientDelivery {
    unacked: BTreeSet<u32>,
    acked: BTreeSet<u32>,
    acked_through: Option<u32>,
    compressor: Option<SnapshotCompressor>,
}

impl ClientDelivery {
    fn acknowledge(&mut self, tick: u32) -> bool {
        if !self.unacked.remove(&tick) {
            return false;
        }
        self.acked.insert(tick);
        loop {
            let expected = match self.acked_through {
                Some(previous) => previous.checked_add(1),
                None => Some(0),
            };
            let Some(expected) = expected else { break; };
            if !self.acked.remove(&expected) {
                break;
            }
            self.acked_through = Some(expected);
        }
        true
    }

    fn expire_before(&mut self, oldest: u32) {
        self.unacked.retain(|tick| *tick >= oldest);
        self.acked.retain(|tick| *tick >= oldest);
        if oldest > 0 {
            let expired_through = oldest - 1;
            if self.acked_through.map_or(true, |current| current < expired_through) {
                self.acked_through = Some(expired_through);
            }
        }
    }
}

/// Authoritative snapshot history with independent client delivery tracking.
#[derive(Debug, Clone)]
pub struct ReplicationServer {
    history: SnapshotHistory,
    clients: BTreeMap<u64, ClientDelivery>,
    last_tick: Option<u32>,
    compression: bool,
    interest: Option<InterestManager>,
}

impl ReplicationServer {
    pub fn new(capacity: usize) -> Result<Self> {
        Ok(Self {
            history: SnapshotHistory::new(capacity)?,
            clients: BTreeMap::new(),
            last_tick: None,
            compression: false,
            interest: None,
        })
    }

    /// Enable opt-in per-client sparse snapshot compression.
    pub fn with_compression(mut self) -> Self {
        self.compression = true;
        self
    }

    /// Enable opt-in per-client area-of-interest filtering.
    pub fn with_interest(mut self, policy: InterestPolicy) -> Self {
        self.interest = Some(InterestManager::new(policy));
        self
    }

    /// Move a client's interest viewer; future snapshots use the new position.
    pub fn set_interest_viewer(&mut self, client_id: u64, viewer: [f64; 3]) -> Result<()> {
        let interest = self.interest.as_mut()
            .ok_or_else(|| KeystoneError::invalid("replication interest is not enabled"))?;
        interest.set_viewer(client_id, viewer)
    }

    /// Register a client and return the latest snapshot for initial sync, if any.
    pub fn register_client(&mut self, client_id: u64) -> Result<Option<Packet>> {
        if self.clients.contains_key(&client_id) {
            return Err(KeystoneError::invalid("replication client is already registered"));
        }
        if self.clients.len() >= MAX_CLIENTS {
            return Err(KeystoneError::invalid("replication server has reached its client limit"));
        }
        let mut delivery = ClientDelivery {
            acked_through: self.last_tick.and_then(|tick| tick.checked_sub(1)),
            compressor: self.compression.then(SnapshotCompressor::new),
            ..ClientDelivery::default()
        };
        let initial = if let Some(tick) = self.last_tick {
            let snapshot = self.history.get(tick)
                .ok_or_else(|| KeystoneError::state("latest replication snapshot is missing"))?
                .clone();
            let view = if let Some(interest) = &mut self.interest {
                interest.register(client_id, [0.0; 3])?;
                match interest.filter(client_id, &snapshot) {
                    Ok(view) => view,
                    Err(error) => {
                        interest.remove(client_id);
                        return Err(error);
                    }
                }
            } else {
                snapshot.clone()
            };
            let packet = if let Some(compressor) = &mut delivery.compressor {
                compressor.compress(view)?
            } else {
                view.into_packet()?
            };
            delivery.unacked.insert(tick);
            Some(packet)
        } else {
            if let Some(interest) = &mut self.interest {
                interest.register(client_id, [0.0; 3])?;
            }
            None
        };
        self.clients.insert(client_id, delivery);
        Ok(initial)
    }

    pub fn remove_client(&mut self, client_id: u64) -> bool {
        let removed = self.clients.remove(&client_id).is_some();
        if let Some(interest) = &mut self.interest {
            interest.remove(client_id);
        }
        removed
    }

    pub fn publish(&mut self, snapshot: Snapshot) -> Result<Vec<(u64, Packet)>> {
        match self.last_tick {
            Some(last) if snapshot.tick <= last => {
                return Err(KeystoneError::invalid("replication snapshots must have increasing ticks"));
            }
            None if snapshot.tick != 0 => {
                return Err(KeystoneError::invalid("the first replication snapshot must be tick zero"));
            }
            _ => {}
        }
        let tick = snapshot.tick;
        self.history.insert(snapshot.clone())?;
        self.last_tick = Some(tick);
        let oldest = self.history.snapshots.keys().next().copied();
        let mut deliveries = Vec::with_capacity(self.clients.len());
        for (client_id, delivery) in &mut self.clients {
            let view = match &mut self.interest {
                Some(interest) => interest.filter(*client_id, &snapshot)?,
                None => snapshot.clone(),
            };
            let packet = if let Some(compressor) = &mut delivery.compressor {
                compressor.compress(view)?
            } else {
                view.into_packet()?
            };
            delivery.unacked.insert(tick);
            if let Some(oldest) = oldest {
                delivery.expire_before(oldest);
            }
            deliveries.push((*client_id, packet));
        }
        Ok(deliveries)
    }

    /// Rebuild an inclusive retained snapshot range for a reconnecting client.
    pub fn resync_snapshots(
        &mut self,
        client_id: u64,
        from_tick: u32,
        to_tick: u32,
    ) -> Result<Vec<Packet>> {
        if !self.clients.contains_key(&client_id) {
            return Err(KeystoneError::invalid("snapshot resync requested an unknown client"));
        }
        if from_tick > to_tick {
            return Ok(Vec::new());
        }
        let span = to_tick as u64 - from_tick as u64 + 1;
        if span > self.history.capacity as u64 {
            return Err(KeystoneError::invalid("snapshot resync exceeds the retained history"));
        }
        let mut packets = Vec::with_capacity(span as usize);
        for tick in from_tick..=to_tick {
            let snapshot = self.history.get(tick)
                .ok_or_else(|| KeystoneError::invalid("snapshot resync range contains a missing tick"))?;
            let view = match &mut self.interest {
                Some(interest) => interest.filter(client_id, snapshot)?,
                None => snapshot.clone(),
            };
            packets.push((tick, view.into_packet()?));
        }
        let delivery = self.clients.get_mut(&client_id)
            .ok_or_else(|| KeystoneError::state("snapshot resync client disappeared"))?;
        for (tick, _) in &packets {
            delivery.unacked.insert(*tick);
        }
        if delivery.compressor.is_some() {
            let mut compressor = SnapshotCompressor::new();
            for (tick, _) in &packets {
                let snapshot = self.history.get(*tick)
                    .ok_or_else(|| KeystoneError::state("snapshot resync baseline is missing"))?;
                let view = match &mut self.interest {
                    Some(interest) => interest.filter(client_id, snapshot)?,
                    None => snapshot.clone(),
                };
                compressor.compress(view)?;
            }
            delivery.compressor = Some(compressor);
        }
        Ok(packets.into_iter().map(|(_, packet)| packet).collect())
    }

    pub fn acknowledge(&mut self, client_id: u64, tick: u32) -> Result<bool> {
        let delivery = self.clients.get_mut(&client_id)
            .ok_or_else(|| KeystoneError::invalid("replication acknowledgement came from an unknown client"))?;
        Ok(delivery.acknowledge(tick))
    }

    pub fn retransmit(&self, client_id: u64) -> Result<Option<(u32, Packet)>> {
        let delivery = self.clients.get(&client_id)
            .ok_or_else(|| KeystoneError::invalid("replication retransmission requested an unknown client"))?;
        let Some(tick) = delivery.unacked.first().copied() else { return Ok(None); };
        let snapshot = self.history.get(tick)
            .ok_or_else(|| KeystoneError::state("replication delivery references an evicted snapshot"))?;
        let view = match &self.interest {
            Some(interest) => interest.preview(client_id, snapshot)?,
            None => snapshot.clone(),
        };
        Ok(Some((tick, view.into_packet()?)))
    }

    pub fn acknowledged_through(&self, client_id: u64) -> Result<Option<u32>> {
        self.clients.get(&client_id)
            .map(|delivery| delivery.acked_through)
            .ok_or_else(|| KeystoneError::invalid("replication status requested an unknown client"))
    }
}
