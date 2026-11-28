//! Deterministic per-client area-of-interest filtering for snapshots.
//!
//! Snapshots are entity-major: each entity occupies `stride` consecutive f64
//! values and its position is the first three values at `position_offset`.
//! Filtering keeps whole entity blocks in ascending id order, so two clients
//! with the same view always receive byte-identical state.

use super::replication::Snapshot;
use crate::error::{KeystoneError, Result};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_INTEREST_ENTITIES: usize = 4096;

/// Entity ids that crossed a client's relevancy boundary on the last filter.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InterestChange {
    pub entered: Vec<usize>,
    pub left: Vec<usize>,
}

/// Geometric rules that decide which entities are relevant to a viewer.
#[derive(Debug, Clone, PartialEq)]
pub struct InterestPolicy {
    pub entity_count: usize,
    pub stride: usize,
    pub position_offset: usize,
    pub radius: f64,
    pub hysteresis: f64,
    always: Vec<usize>,
}

impl InterestPolicy {
    pub fn new(
        entity_count: usize,
        stride: usize,
        position_offset: usize,
        radius: f64,
        hysteresis: f64,
    ) -> Result<Self> {
        if entity_count == 0 || entity_count > MAX_INTEREST_ENTITIES {
            return Err(KeystoneError::invalid("interest entity count is invalid"));
        }
        if stride < 3 || position_offset.checked_add(3).map(|end| end > stride).unwrap_or(true) {
            return Err(KeystoneError::invalid("interest position must fit inside the entity stride"));
        }
        let finite = |value: f64| value.is_finite() && value >= 0.0;
        if !finite(radius) || !finite(hysteresis) {
            return Err(KeystoneError::invalid("interest radius and hysteresis must be finite and non-negative"));
        }
        Ok(Self { entity_count, stride, position_offset, radius, hysteresis, always: Vec::new() })
    }

    /// Mark entity ids that are always relevant, regardless of distance.
    pub fn with_always(mut self, ids: &[usize]) -> Result<Self> {
        for id in ids {
            if *id >= self.entity_count {
                return Err(KeystoneError::invalid("always-relevant entity id is out of range"));
            }
        }
        let mut always = ids.to_vec();
        always.sort_unstable();
        always.dedup();
        self.always = always;
        Ok(self)
    }

    pub fn validate_snapshot(&self, values: &[f64]) -> Result<()> {
        let expected = self.entity_count.checked_mul(self.stride)
            .ok_or_else(|| KeystoneError::invalid("interest snapshot shape overflow"))?;
        if values.len() != expected {
            return Err(KeystoneError::invalid("interest snapshot shape does not match its policy"));
        }
        Ok(())
    }

    fn select(
        &self,
        values: &[f64],
        viewer: [f64; 3],
        previous: &BTreeSet<usize>,
    ) -> Result<BTreeSet<usize>> {
        self.validate_snapshot(values)?;
        let extended = self.radius + self.hysteresis;
        let mut relevant = BTreeSet::new();
        for id in 0..self.entity_count {
            if self.always.binary_search(&id).is_ok() {
                relevant.insert(id);
                continue;
            }
            let base = id * self.stride + self.position_offset;
            let dx = values[base] - viewer[0];
            let dy = values[base + 1] - viewer[1];
            let dz = values[base + 2] - viewer[2];
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            if distance <= self.radius || (previous.contains(&id) && distance <= extended) {
                relevant.insert(id);
            }
        }
        Ok(relevant)
    }

    fn project(&self, values: &[f64], relevant: &BTreeSet<usize>) -> Vec<f64> {
        let mut projected = Vec::with_capacity(relevant.len() * self.stride);
        for id in relevant {
            let start = id * self.stride;
            projected.extend_from_slice(&values[start..start + self.stride]);
        }
        projected
    }
}

/// Per-client viewer state and the relevancy it retained on the last filter.
#[derive(Debug, Clone)]
struct InterestClient {
    viewer: [f64; 3],
    reported: BTreeSet<usize>,
    pending: InterestChange,
}

/// Deterministic filtering state for any number of replication clients.
#[derive(Debug, Clone)]
pub struct InterestManager {
    policy: InterestPolicy,
    clients: BTreeMap<u64, InterestClient>,
}

impl InterestManager {
    pub fn new(policy: InterestPolicy) -> Self {
        Self { policy, clients: BTreeMap::new() }
    }

    pub fn register(&mut self, client_id: u64, viewer: [f64; 3]) -> Result<()> {
        require_finite(viewer)?;
        if self.clients.contains_key(&client_id) {
            return Err(KeystoneError::invalid("interest client is already registered"));
        }
        self.clients.insert(client_id, InterestClient {
            viewer,
            reported: BTreeSet::new(),
            pending: InterestChange::default(),
        });
        Ok(())
    }

    pub fn remove(&mut self, client_id: u64) -> bool {
        self.clients.remove(&client_id).is_some()
    }

    pub fn set_viewer(&mut self, client_id: u64, viewer: [f64; 3]) -> Result<()> {
        require_finite(viewer)?;
        let client = self.clients.get_mut(&client_id)
            .ok_or_else(|| KeystoneError::invalid("interest viewer belongs to an unknown client"))?;
        client.viewer = viewer;
        Ok(())
    }

    /// Select and project a snapshot for one client, retaining relevancy for hysteresis.
    pub fn filter(&mut self, client_id: u64, snapshot: &Snapshot) -> Result<Snapshot> {
        let client = self.clients.get_mut(&client_id)
            .ok_or_else(|| KeystoneError::invalid("interest filter requested an unknown client"))?;
        let relevant = self.policy.select(&snapshot.values, client.viewer, &client.reported)?;
        let entered = relevant.difference(&client.reported).copied().collect();
        let left = client.reported.difference(&relevant).copied().collect();
        client.pending = InterestChange { entered, left };
        client.reported = relevant.clone();
        let values = self.policy.project(&snapshot.values, &relevant);
        Snapshot::new(snapshot.tick, values)
    }

    /// Take the enter/leave events accumulated by the last filter for a client.
    pub fn drain_changes(&mut self, client_id: u64) -> Result<InterestChange> {
        let client = self.clients.get_mut(&client_id)
            .ok_or_else(|| KeystoneError::invalid("interest events requested an unknown client"))?;
        Ok(std::mem::take(&mut client.pending))
    }

    pub fn relevant(&self, client_id: u64) -> Result<&BTreeSet<usize>> {
        self.clients.get(&client_id)
            .map(|client| &client.reported)
            .ok_or_else(|| KeystoneError::invalid("interest status requested an unknown client"))
    }

    /// Project a snapshot with current state without changing relevancy.
    pub fn preview(&self, client_id: u64, snapshot: &Snapshot) -> Result<Snapshot> {
        let client = self.clients.get(&client_id)
            .ok_or_else(|| KeystoneError::invalid("interest preview requested an unknown client"))?;
        let relevant = self.policy.select(&snapshot.values, client.viewer, &client.reported)?;
        let values = self.policy.project(&snapshot.values, &relevant);
        Snapshot::new(snapshot.tick, values)
    }
}

fn require_finite(viewer: [f64; 3]) -> Result<()> {
    if viewer.iter().any(|value| !value.is_finite()) {
        return Err(KeystoneError::invalid("interest viewer must be finite"));
    }
    Ok(())
}
