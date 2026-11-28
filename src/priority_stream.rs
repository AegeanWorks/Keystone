//! Real-time priority asset streaming with byte/resident budgets and
//! explicit eviction feedback, built on the existing LOD and lifecycle cores.

use crate::asset_server::{AssetHandle, AssetServer, LoadState};
use crate::error::{KeystoneError, Result};
use crate::lod::LodGroup;
use crate::stream_state::{transition, StreamEvent, StreamState};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// One streamable asset request with an externally computed priority.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamRequest {
    pub id: String,
    pub group: String,
    pub level: String,
    pub priority: f64,
    pub distance: f64,
    pub bytes: u64,
}

impl StreamRequest {
    pub fn new(
        id: &str, group: &str, level: &str, priority: f64, distance: f64, bytes: u64,
    ) -> Result<Self> {
        if id.trim().is_empty() || group.trim().is_empty() || level.trim().is_empty() {
            return Err(KeystoneError::invalid("stream request names must be non-blank"));
        }
        if !priority.is_finite() || !distance.is_finite() || distance < 0.0 {
            return Err(KeystoneError::invalid("stream priority/distance must be finite"));
        }
        Ok(Self {
            id: id.to_string(), group: group.to_string(), level: level.to_string(),
            priority, distance, bytes,
        })
    }
}

/// Admission limits for one streaming frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamPolicy {
    pub max_resident: usize,
    pub max_bytes: u64,
}

impl StreamPolicy {
    pub fn new(max_resident: usize, max_bytes: u64) -> Result<Self> {
        if max_resident == 0 || max_bytes == 0 {
            return Err(KeystoneError::invalid("stream limits must be positive"));
        }
        Ok(Self { max_resident, max_bytes })
    }
}

/// One eviction fact returned to the caller.
#[derive(Debug, Clone, PartialEq)]
pub struct Eviction {
    pub id: String,
    pub reason: &'static str,
}

impl Eviction {
    pub fn report(&self) -> Value { json!({"id": self.id, "reason": self.reason}) }
}

/// Decisions produced by one streaming frame.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamTick {
    pub admitted: Vec<String>,
    pub evicted: Vec<Eviction>,
    pub resident: Vec<String>,
    pub bytes: u64,
}

impl StreamTick {
    pub fn report(&self) -> Value {
        json!({
            "admitted": self.admitted,
            "evicted": self.evicted.iter().map(|e| e.report()).collect::<Vec<_>>(),
            "resident": self.resident, "bytes": self.bytes,
        })
    }
}

/// Deterministic priority-based stream with lifecycle state per asset id.
#[derive(Debug, Clone)]
pub struct PriorityStream {
    pending: Vec<StreamRequest>,
    resident: Vec<StreamRequest>,
    states: BTreeMap<String, StreamState>,
    feedback: Vec<Eviction>,
    last: StreamTick,
    next_id: u64,
}

impl Default for PriorityStream {
    fn default() -> Self {
        Self {
            pending: Vec::new(), resident: Vec::new(), states: BTreeMap::new(),
            feedback: Vec::new(),
            last: StreamTick { admitted: Vec::new(), evicted: Vec::new(), resident: Vec::new(), bytes: 0 },
            next_id: 0,
        }
    }
}

impl PriorityStream {
    pub fn new() -> Self { Self::default() }

    /// Queue a request, replacing an existing pending/resident entry with the
    /// same id so priorities can change between frames.
    pub fn submit(&mut self, request: StreamRequest) {
        self.pending.retain(|entry| entry.id != request.id);
        self.resident.retain(|entry| entry.id != request.id);
        self.pending.push(request);
    }

    /// Queue the selected LOD of a group with distance-derived priority.
    pub fn submit_lod(&mut self, group: &LodGroup, bytes: u64) -> Result<()> {
        let mut copy = group.clone();
        let level = copy.select(0.05);
        let distance = copy.position.length();
        self.submit(StreamRequest::new(
            &copy.id, &copy.id, &level.name, 1.0 / (1.0 + distance), distance, bytes)?);
        Ok(())
    }

    fn state_for(&self, id: &str) -> StreamState {
        self.states.get(id).cloned().unwrap_or(StreamState::Idle)
    }

    fn set_state(&mut self, id: &str, state: StreamState) {
        self.states.insert(id.to_string(), state);
    }

    /// Admit as many pending requests as the policy allows, evicting the
    /// lowest-priority resident first. Returns this frame's decisions.
    pub fn tick(&mut self, policy: &StreamPolicy) -> Result<StreamTick> {
        let mut candidates = std::mem::take(&mut self.pending);
        candidates.sort_by(|a, b| {
            b.priority.total_cmp(&a.priority)
                .then(a.distance.total_cmp(&b.distance))
                .then(a.id.cmp(&b.id))
        });
        let mut admitted = Vec::new();
        let mut evicted = Vec::new();
        let mut bytes = self.resident.iter().map(|entry| entry.bytes).sum::<u64>();
        'candidate_loop: for candidate in candidates {
            if candidate.bytes > policy.max_bytes {
                evicted.push(Eviction { id: candidate.id.clone(), reason: "oversize" });
                continue;
            }
            while !self.resident.is_empty()
                && (self.resident.len() >= policy.max_resident
                    || bytes + candidate.bytes > policy.max_bytes)
            {
                let victim = self.resident.iter().enumerate()
                    .min_by(|(_, a), (_, b)| {
                        a.priority.total_cmp(&b.priority)
                            .then(b.distance.total_cmp(&a.distance))
                            .then(a.id.cmp(&b.id))
                    }).map(|(index, _)| index).unwrap();
                if self.resident[victim].priority >= candidate.priority {
                    evicted.push(Eviction { id: candidate.id.clone(), reason: "priority" });
                    continue 'candidate_loop;
                }
                let removed = self.resident.remove(victim);
                bytes = bytes.saturating_sub(removed.bytes);
                let id = removed.id.clone();
                self.set_state(&id, transition(self.state_for(&id), StreamEvent::Release));
                self.states.remove(&id);
                evicted.push(Eviction { id, reason: "budget" });
            }
            let slot = self.next_id;
            self.next_id += 1;
            let mut state = transition(self.state_for(&candidate.id), StreamEvent::Request(slot));
            state = transition(state, StreamEvent::Begin);
            state = transition(state, StreamEvent::Complete);
            self.set_state(&candidate.id, state);
            bytes += candidate.bytes;
            admitted.push(candidate.id.clone());
            self.resident.push(candidate);
        }
        let resident = self.resident.iter().map(|entry| entry.id.clone()).collect();
        self.last = StreamTick { admitted, evicted: evicted.clone(), resident, bytes };
        self.feedback = evicted;
        Ok(self.last.clone())
    }

    pub fn feedback(&self) -> Vec<Eviction> { self.feedback.clone() }

    pub fn last_tick(&self) -> StreamTick { self.last.clone() }

    pub fn state_of(&self, id: &str) -> Option<LoadState> {
        match self.states.get(id) {
            Some(StreamState::Ready(_)) => Some(LoadState::Ready),
            Some(StreamState::Failed(_, _)) => Some(LoadState::Failed),
            Some(_) => Some(LoadState::Queued),
            None => None,
        }
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "pending": self.pending.len(),
            "resident": self.resident.iter().map(|e| e.id.clone()).collect::<Vec<_>>(),
            "bytes": self.last.bytes, "tick": self.last.report(),
        })
    }
}

/// Asset-server shell driven by streaming decisions.
pub struct StreamingServer {
    inner: AssetServer<crate::content_build::CookedAsset>,
    handles: BTreeMap<String, AssetHandle<crate::content_build::CookedAsset>>,
}

impl Default for StreamingServer {
    fn default() -> Self {
        Self { inner: AssetServer::new(), handles: BTreeMap::new() }
    }
}

impl StreamingServer {
    pub fn new() -> Self { Self::default() }

    /// Load admitted ids, release evicted ids, then pump queued loads.
    pub fn pump(
        &mut self, tick: &StreamTick, paths: &BTreeMap<String, PathBuf>,
    ) -> usize {
        for eviction in &tick.evicted {
            if let Some(handle) = self.handles.remove(&eviction.id) { self.inner.unload(handle); }
        }
        for id in &tick.admitted {
            if self.handles.contains_key(id) { continue; }
            if let Some(path) = paths.get(id) {
                let handle = self.inner.load(path);
                self.handles.insert(id.clone(), handle);
            }
        }
        self.inner.update(|path| crate::content_build::CookedAsset::from_path(path))
    }

    pub fn state_of(&self, id: &str) -> Option<LoadState> {
        self.handles.get(id).and_then(|handle| self.inner.state(handle.clone()))
    }

    pub fn bytes_of(&self, id: &str) -> Option<Vec<u8>> {
        self.handles.get(id)
            .and_then(|handle| self.inner.get(handle.clone()))
            .map(|asset| asset.bytes.clone())
    }

    pub fn report(&self) -> Value { self.inner.report() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_validation_rejects_blank_names() {
        assert!(StreamRequest::new(" ", "g", "l", 0.5, 1.0, 1).is_err());
    }

    #[test]
    fn empty_tick_reports_zero_bytes() {
        let mut stream = PriorityStream::new();
        let tick = stream.tick(&StreamPolicy::new(1, 1).unwrap()).unwrap();
        assert_eq!(tick.bytes, 0);
    }
}
