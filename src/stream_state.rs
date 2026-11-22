//! Pure functional core for asset-streaming lifecycle.
//!
//! No I/O, no clock, no `Result`, no panics: a total transition function over a
//! typed state and typed events. The imperative shell (`AssetStream`) performs
//! the I/O and feeds events back. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

use serde_json::{json, Value};

/// Lifecycle state of one streaming slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamState {
    Idle,
    Queued(u64),
    Loading(u64),
    Ready(u64),
    Failed(u64, String),
}

/// Inputs accepted by the core. Each is a fact that already happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    Request(u64),
    Begin,
    Complete,
    Fail(String),
    Release,
}

/// A pure instruction for the shell. The core never performs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamAction {
    None,
    BeginLoad(u64),
    Wait,
}

/// Total transition function: every `(state, event)` pair returns a state.
pub fn transition(state: StreamState, event: StreamEvent) -> StreamState {
    match (state, event) {
        (StreamState::Idle, StreamEvent::Request(id)) => StreamState::Queued(id),

        (StreamState::Queued(id), StreamEvent::Begin) => StreamState::Loading(id),
        (StreamState::Queued(id), StreamEvent::Fail(reason)) => StreamState::Failed(id, reason),

        (StreamState::Loading(id), StreamEvent::Complete) => StreamState::Ready(id),
        (StreamState::Loading(id), StreamEvent::Fail(reason)) => StreamState::Failed(id, reason),

        (StreamState::Failed(_, _), StreamEvent::Release) => StreamState::Idle,
        (StreamState::Ready(_), StreamEvent::Release) => StreamState::Idle,

        // Inert pairs: duplicates, out-of-order facts, requests while busy.
        (state, _) => state,
    }
}

/// Pure projection from state to the next shell action.
pub fn next_action(state: StreamState) -> StreamAction {
    match state {
        StreamState::Queued(id) => StreamAction::BeginLoad(id),
        StreamState::Loading(_) => StreamAction::Wait,
        _ => StreamAction::None,
    }
}

/// Imperative shell: owns I/O, drives the pure core through events.
pub struct AssetStream<T> {
    core: StreamState,
    server: crate::asset_server::AssetServer<T>,
    pending: Option<(u64, std::path::PathBuf)>,
    active: Option<crate::asset_server::AssetHandle<T>>,
}

impl<T> Default for AssetStream<T> {
    fn default() -> Self {
        Self {
            core: StreamState::Idle,
            server: crate::asset_server::AssetServer::new(),
            pending: None,
            active: None,
        }
    }
}

impl<T: Clone> AssetStream<T> {
    pub fn new() -> Self { Self::default() }
    pub fn state(&self) -> &StreamState { &self.core }

    /// Request a load. I/O is deferred to `pump`.
    pub fn request(&mut self, id: u64, path: impl AsRef<std::path::Path>) {
        self.core = transition(self.core.clone(), StreamEvent::Request(id));
        if matches!(self.core, StreamState::Queued(_)) {
            self.pending = Some((id, path.as_ref().to_path_buf()));
        }
    }

    /// Advance one edge step: queue into the asset server, then resolve it.
    /// The only I/O here is `loader` supplied by the caller.
    pub fn pump<F>(&mut self, loader: F) -> usize
    where F: Fn(&std::path::Path) -> crate::error::Result<T> {
        match next_action(self.core.clone()) {
            StreamAction::BeginLoad(id) => {
                if let Some((pending_id, path)) = self.pending.take() {
                    if pending_id != id { return 0; }
                    self.active = Some(self.server.load(path));
                    self.core = transition(self.core.clone(), StreamEvent::Begin);
                    return 1;
                }
                0
            }
            StreamAction::Wait => {
                let count = self.server.update(loader);
                if let Some(handle) = self.active.clone() {
                    use crate::asset_server::LoadState;
                    match self.server.state(handle.clone()) {
                        Some(LoadState::Ready) => {
                            self.core = transition(self.core.clone(), StreamEvent::Complete);
                        }
                        Some(LoadState::Failed) => {
                            let reason = self.server.error(handle.clone()).unwrap_or("load failed").to_string();
                            self.core = transition(self.core.clone(), StreamEvent::Fail(reason));
                        }
                        _ => {}
                    }
                }
                count
            }
            StreamAction::None => 0,
        }
    }

    pub fn release(&mut self) {
        self.core = transition(self.core.clone(), StreamEvent::Release);
        if let Some(handle) = self.active.take() { self.server.unload(handle); }
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "state": self.core.to_json(), "queued": self.server.len()})
    }
}

impl StreamState {
    pub fn id(&self) -> Option<u64> {
        match self {
            Self::Idle => None,
            Self::Queued(id) | Self::Loading(id) | Self::Ready(id) | Self::Failed(id, _) => Some(*id),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Idle => json!({"state": "idle"}),
            Self::Queued(id) => json!({"state": "queued", "id": id}),
            Self::Loading(id) => json!({"state": "loading", "id": id}),
            Self::Ready(id) => json!({"state": "ready", "id": id}),
            Self::Failed(id, reason) => json!({"state": "failed", "id": id, "reason": reason}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_never_panics_on_any_pair() {
        let states = [
            StreamState::Idle,
            StreamState::Queued(1),
            StreamState::Loading(1),
            StreamState::Ready(1),
            StreamState::Failed(1, "x".into()),
        ];
        let events = [
            StreamEvent::Request(2), StreamEvent::Begin, StreamEvent::Complete,
            StreamEvent::Fail("y".into()), StreamEvent::Release,
        ];
        for state in states {
            for event in events.clone() {
                let next = transition(state.clone(), event);
                let _ = next_action(next);
            }
        }
    }
}
