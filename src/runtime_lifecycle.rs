//! Pure functional core for component and engine lifecycle decisions.
//!
//! No trait objects, no scene, no clock: all inputs are plain facts copied by
//! the shell, and all outputs are data the shell applies. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

/// Component-runtime state: whether it is running, the tick count and the
/// indices already started.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComponentState {
    pub running: bool,
    pub frame: usize,
    pub started: Vec<usize>,
}

/// Result of one `update` decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePlan {
    pub state: ComponentState,
    pub late_starts: Vec<usize>,
    pub update_count: usize,
}

/// Result of one `stop` decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopPlan {
    pub state: ComponentState,
    pub stop_count: usize,
}

pub mod component {
    use super::*;

    pub fn start(state: &ComponentState, hook_bearers: &[usize]) -> Result<ComponentState, String> {
        if state.running { return Err("lifecycle runtime is already running".to_string()); }
        Ok(ComponentState { running: true, frame: 0, started: hook_bearers.to_vec() })
    }

    pub fn update(
        state: &ComponentState, dt: f64, hook_bearers: &[usize], update_bearers: &[usize],
    ) -> Result<UpdatePlan, String> {
        if !state.running { return Err("lifecycle runtime is not running".to_string()); }
        if !dt.is_finite() || dt < 0.0 {
            return Err("lifecycle dt must be finite and non-negative".to_string());
        }
        let late_starts: Vec<usize> = hook_bearers.iter().copied()
            .filter(|index| !state.started.contains(index)).collect();
        let mut started = state.started.clone();
        started.extend(late_starts.iter().copied());
        Ok(UpdatePlan {
            state: ComponentState { running: true, frame: state.frame + 1, started },
            late_starts,
            update_count: update_bearers.len(),
        })
    }

    pub fn stop(state: &ComponentState, stop_bearers: &[usize]) -> Result<StopPlan, String> {
        if !state.running { return Err("lifecycle runtime is not running".to_string()); }
        Ok(StopPlan {
            state: ComponentState { running: false, frame: state.frame, started: Vec::new() },
            stop_count: stop_bearers.len(),
        })
    }
}

/// Engine clock/pause state.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EngineState {
    pub time: f64,
    pub frames: usize,
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineEvent {
    TogglePause,
    Resume,
    Tick,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineDecision {
    pub state: EngineState,
    pub run_systems: bool,
    pub frames: usize,
    pub time: f64,
}

pub mod engine {
    use super::*;

    /// Total transition. A tick while paused produces no simulation work.
    pub fn transition(state: EngineState, event: EngineEvent, step: f64) -> EngineDecision {
        match event {
            EngineEvent::TogglePause => EngineDecision {
                state: EngineState { paused: !state.paused, ..state },
                run_systems: false, frames: state.frames, time: state.time,
            },
            EngineEvent::Resume => EngineDecision {
                state: EngineState { paused: false, ..state },
                run_systems: false, frames: state.frames, time: state.time,
            },
            EngineEvent::Tick if state.paused => EngineDecision {
                state, run_systems: false, frames: state.frames, time: state.time,
            },
            EngineEvent::Tick => EngineDecision {
                state: EngineState {
                    time: state.time + step, frames: state.frames + 1, paused: false,
                },
                run_systems: true,
                frames: state.frames + 1,
                time: state.time + step,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cores_are_total() {
        for event in [EngineEvent::TogglePause, EngineEvent::Resume, EngineEvent::Tick] {
            let _ = engine::transition(EngineState::default(), event, 0.016);
        }
        let state = ComponentState::default();
        let _ = component::start(&state, &[]);
        let _ = component::update(&state, 0.1, &[], &[]);
        let _ = component::stop(&state, &[]);
    }
}
