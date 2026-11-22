//! Pure functional core for the fixed-step frame loop.
//!
//! No clock, no ECS, no `Result`: a typed `FrameState` plus typed `FrameEvent`s
//! and a total `decide` function. The imperative shell (`runtime::Application`)
//! reads the world resource for scale, drives the core, then performs the actual
//! simulation side effects. See `reports/keystone-architecture-audit-2026-11-22.md`.

use crate::replay::FIXED_STEP;

/// All frame-loop state that decisions depend on. Value-based and cheap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameState {
    time: f64,
    frame: u64,
    scale: f64,
    paused: bool,
}

impl FrameState {
    /// The minimum accepted time scale: strictly positive, finite simulation.
    pub const MIN_SCALE: f64 = 1e-6;

    pub fn new() -> Self {
        Self { time: 0.0, frame: 0, scale: 1.0, paused: false }
    }

    pub fn with_time(mut self, time: f64) -> Self { self.time = time; self }
    pub fn with_frame(mut self, frame: u64) -> Self { self.frame = frame; self }
    pub fn with_paused(mut self, paused: bool) -> Self { self.paused = paused; self }

    /// Clamp to a strictly positive, finite scale (a negative/zero scale would
    /// make time run backwards or freeze the simulation).
    pub fn with_scale(mut self, scale: f64) -> Self {
        self.scale = if scale.is_finite() && scale > 0.0 { scale } else { Self::MIN_SCALE };
        self
    }

    pub fn time(&self) -> f64 { self.time }
    pub fn frame(&self) -> u64 { self.frame }
    pub fn scale(&self) -> f64 { self.scale }
    pub fn paused(&self) -> bool { self.paused }

    /// Project a decision back into state. Pure: no side effects.
    pub fn apply(&self, decision: &FrameDecision) -> Self {
        Self {
            time: decision.time,
            frame: decision.frame,
            scale: self.scale,
            paused: decision.pause,
        }
    }
}

impl Default for FrameState {
    fn default() -> Self { Self::new() }
}

/// Facts the core accepts. `Tick` advances, the others are mode changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameEvent {
    Tick,
    Pause,
    Resume,
}

/// Pure instruction describing what the shell should do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameDecision {
    /// Simulation delta to publish to the world.
    pub dt: f64,
    /// Whether the shell must run systems and call `game.update`.
    pub step: bool,
    /// Frame index after this decision.
    pub frame: u64,
    /// Simulation time after this decision.
    pub time: f64,
    /// Paused flag after this decision.
    pub pause: bool,
}

/// Total transition from `(state, event)` to a decision. Never panics.
pub fn decide(state: &FrameState, event: FrameEvent) -> FrameDecision {
    match event {
        FrameEvent::Tick if state.paused => FrameDecision {
            dt: 0.0, step: false, frame: state.frame, time: state.time, pause: true,
        },
        FrameEvent::Tick => {
            let dt = FIXED_STEP * state.scale;
            FrameDecision {
                dt,
                step: true,
                frame: state.frame + 1,
                time: state.time + dt,
                pause: false,
            }
        }
        FrameEvent::Pause => FrameDecision {
            dt: 0.0, step: false, frame: state.frame, time: state.time, pause: true,
        },
        FrameEvent::Resume => FrameDecision {
            dt: 0.0, step: false, frame: state.frame, time: state.time, pause: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_is_total_for_every_pair() {
        let states = [
            FrameState::new(),
            FrameState::new().with_paused(true),
            FrameState::new().with_scale(3.0).with_frame(7).with_time(2.5),
        ];
        for state in states {
            for event in [FrameEvent::Tick, FrameEvent::Pause, FrameEvent::Resume] {
                let decision = decide(&state, event);
                let _ = state.apply(&decision);
            }
        }
    }
}
