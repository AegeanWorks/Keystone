//! Pure functional core for the handle-based asset lifecycle.
//!
//! No filesystem, no loader closure, no clocks: a typed `LoadPhase`, typed
//! `LoadEvent`s and a total `transition`. `AssetServer` is the imperative shell
//! that owns the `HashMap` and calls a caller-supplied loader at the edge. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

use serde_json::{json, Value};

/// Lifecycle phase of one handle. `Failed` carries its reason as pure data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadPhase {
    Untracked,
    Queued,
    Ready,
    Failed(String),
}

impl LoadPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Untracked => "untracked",
            Self::Queued => "queued",
            Self::Ready => "ready",
            Self::Failed(_) => "failed",
        }
    }

    pub fn rejection(&self) -> Option<&str> {
        match self { Self::Failed(reason) => Some(reason), _ => None }
    }

    /// Compatible with the public `LoadState` projection used by callers.
    pub fn is_ready(&self) -> bool { matches!(self, Self::Ready) }
}

/// Facts reported by the shell. They carry outcomes, not I/O handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadEvent {
    Queued,
    Resolved,
    Failed(String),
    Released,
}

/// Pure instruction for the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleAction {
    None,
    Load,
}

/// Total transition: every `(phase, event)` returns a phase.
pub fn transition(phase: LoadPhase, event: LoadEvent) -> LoadPhase {
    match (phase, event) {
        (LoadPhase::Untracked, LoadEvent::Queued) => LoadPhase::Queued,
        (LoadPhase::Queued, LoadEvent::Resolved) => LoadPhase::Ready,
        (LoadPhase::Queued, LoadEvent::Failed(reason)) => LoadPhase::Failed(reason),
        (_, LoadEvent::Released) => LoadPhase::Untracked,
        // Out-of-order and duplicate facts are inert, never panics.
        (phase, _) => phase,
    }
}

pub fn next_action(phase: &LoadPhase) -> LifecycleAction {
    match phase { LoadPhase::Queued => LifecycleAction::Load, _ => LifecycleAction::None }
}

/// Pure projection of all phases into the stable report shape.
pub fn summarize(phases: &[LoadPhase]) -> Value {
    let mut queued = 0usize;
    let mut ready = 0usize;
    let mut failed = 0usize;
    for phase in phases {
        match phase {
            LoadPhase::Queued => queued += 1,
            LoadPhase::Ready => ready += 1,
            LoadPhase::Failed(_) => failed += 1,
            LoadPhase::Untracked => {}
        }
    }
    json!({"total": phases.len(), "queued": queued, "ready": ready, "failed": failed})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_total() {
        let phases = [LoadPhase::Untracked, LoadPhase::Queued, LoadPhase::Failed("x".into())];
        let events = [
            LoadEvent::Queued, LoadEvent::Resolved,
            LoadEvent::Failed("y".into()), LoadEvent::Released,
        ];
        for phase in phases {
            for event in events.clone() {
                let _ = next_action(&transition(phase.clone(), event));
            }
        }
    }
}
