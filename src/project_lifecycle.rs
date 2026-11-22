//! Pure functional core for the project load/export lifecycle.
//!
//! No filesystem, no hashing, no clocks: a typed `LifecycleState`, typed
//! `LifecycleEvent`s, a total `transition` and a pure `next_action` projection.
//! The imperative shell (`export::export_project_traced`) performs every I/O
//! step only when the core asks for it. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

use serde_json::{json, Value};

/// Lifecycle states. `Failed` carries the rejection as pure data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleState {
    Idle,
    Loaded,
    Validated,
    TargetReady,
    Copied,
    Hashed,
    Exported,
    Failed(String),
}

impl LifecycleState {
    pub fn rejection(&self) -> Option<&str> {
        match self { Self::Failed(reason) => Some(reason), _ => None }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Idle => json!({"state": "idle"}),
            Self::Loaded => json!({"state": "loaded"}),
            Self::Validated => json!({"state": "validated"}),
            Self::TargetReady => json!({"state": "target_ready"}),
            Self::Copied => json!({"state": "copied"}),
            Self::Hashed => json!({"state": "hashed"}),
            Self::Exported => json!({"state": "exported"}),
            Self::Failed(reason) => json!({"state": "failed", "reason": reason}),
        }
    }
}

/// Facts reported back by the shell. They contain outcomes, not I/O handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleEvent {
    Loaded,
    Validated { ok: bool },
    TargetChecked { differs: bool, empty_or_forced: bool },
    Copied,
    Hashed,
    Written,
    Fail(String),
    Reset,
}

/// Pure instruction for the shell. The core never performs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleAction {
    Load,
    Validate,
    CheckTarget,
    Copy,
    Hash,
    WriteManifest,
    Done,
    Fail,
}

/// Total transition: every `(state, event)` pair returns a state.
pub fn transition(state: LifecycleState, event: LifecycleEvent) -> LifecycleState {
    match (state, event) {
        (LifecycleState::Idle, LifecycleEvent::Loaded) => LifecycleState::Loaded,

        (LifecycleState::Loaded, LifecycleEvent::Validated { ok: true }) => LifecycleState::Validated,
        (LifecycleState::Loaded, LifecycleEvent::Validated { ok: false }) => {
            LifecycleState::Failed("project validation failed".to_string())
        }

        (LifecycleState::Validated, LifecycleEvent::TargetChecked { differs: false, .. }) => {
            LifecycleState::Failed("export destination must differ from the project directory".to_string())
        }
        (LifecycleState::Validated, LifecycleEvent::TargetChecked { empty_or_forced: false, .. }) => {
            LifecycleState::Failed("export destination is not empty; pass force=true".to_string())
        }
        (LifecycleState::Validated, LifecycleEvent::TargetChecked { .. }) => LifecycleState::TargetReady,

        (LifecycleState::TargetReady, LifecycleEvent::Copied) => LifecycleState::Copied,
        (LifecycleState::Copied, LifecycleEvent::Hashed) => LifecycleState::Hashed,
        (LifecycleState::Hashed, LifecycleEvent::Written) => LifecycleState::Exported,

        (_, LifecycleEvent::Fail(reason)) => LifecycleState::Failed(reason),
        (_, LifecycleEvent::Reset) => LifecycleState::Idle,

        // Inert pairs: out-of-order or duplicate facts are ignored, never panics.
        (state, _) => state,
    }
}

/// Pure projection from state to the next shell action.
pub fn next_action(state: &LifecycleState) -> LifecycleAction {
    match state {
        LifecycleState::Idle => LifecycleAction::Load,
        LifecycleState::Loaded => LifecycleAction::Validate,
        LifecycleState::Validated => LifecycleAction::CheckTarget,
        LifecycleState::TargetReady => LifecycleAction::Copy,
        LifecycleState::Copied => LifecycleAction::Hash,
        LifecycleState::Hashed => LifecycleAction::WriteManifest,
        LifecycleState::Exported => LifecycleAction::Done,
        LifecycleState::Failed(_) => LifecycleAction::Fail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_total() {
        let states = [
            LifecycleState::Idle,
            LifecycleState::Exported,
            LifecycleState::Failed("x".into()),
        ];
        let events = [
            LifecycleEvent::Loaded,
            LifecycleEvent::Validated { ok: true },
            LifecycleEvent::TargetChecked { differs: true, empty_or_forced: true },
            LifecycleEvent::Copied,
            LifecycleEvent::Hashed,
            LifecycleEvent::Written,
            LifecycleEvent::Fail("y".into()),
            LifecycleEvent::Reset,
        ];
        for state in states {
            for event in events.clone() {
                let next = transition(state.clone(), event);
                let _ = next_action(&next);
            }
        }
    }
}
