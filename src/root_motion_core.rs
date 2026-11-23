//! Pure functional core for the root-motion playback clock.
//!
//! No clip sampling, no transform composition: given the clock facts, decide
//! where the window begins/ends, how many loops crossed, and the new time.
//! `RootMotionPlayer` applies the plan to the clip at the edge. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionState {
    pub time: f64,
    pub looped: bool,
}

impl MotionState {
    pub fn new(time: f64) -> Self { Self { time, looped: false } }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub time: f64,
    pub looped: bool,
    pub begin: f64,
    pub finish: f64,
    pub cycles: u64,
    pub end: f64,
    pub non_loop: bool,
}

/// Total clock decision. Rejects invalid dt or a window spanning too many loops.
pub fn transition(state: MotionState, dt: f64, speed: f64, duration: f64,
                  loop_enabled: bool) -> Result<Plan, String> {
    if !dt.is_finite() || dt < 0.0 {
        return Err("root motion player dt must be non-negative and finite".to_string());
    }
    let distance = dt * speed;
    let safe_duration = duration.max(1e-12);
    if distance / safe_duration > 1000.0 {
        return Err("root motion player dt spans too many loops".to_string());
    }
    if !loop_enabled {
        let begin = state.time.min(duration);
        let finish = (state.time + distance).min(duration);
        return Ok(Plan {
            time: finish, looped: false, begin, finish, cycles: 0, end: finish, non_loop: true,
        });
    }
    let phase = state.time % duration;
    let end_absolute = phase + distance;
    let cycles = (end_absolute / duration) as u64;
    let end = end_absolute - cycles as f64 * duration;
    Ok(Plan {
        time: state.time + distance,
        looped: cycles > 0,
        begin: phase,
        finish: end,
        cycles,
        end,
        non_loop: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total() {
        for loop_enabled in [true, false] {
            for dt in [0.0, 0.1, 1.0] {
                let _ = transition(MotionState::new(0.0), dt, 1.0, 2.0, loop_enabled);
            }
        }
    }
}
