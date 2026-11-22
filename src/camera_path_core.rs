//! Pure functional core for camera-path playback time and completion.
//!
//! No path sampling, no keys, no clock: a typed state plus typed events and a
//! total transition returning a typed rejection string. `CameraPathPlayer` is
//! the shell that samples the path and publishes the resulting pose. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

/// Playback cursor. `done` is true only for a non-looping path at its end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaybackState {
    pub time: f64,
    pub done: bool,
}

/// Facts the shell supplies to the core.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlaybackEvent {
    Advance { dt: f64, speed: f64, duration: f64, loop_enabled: bool },
    Seek { time: f64, duration: f64, loop_enabled: bool },
    Reset,
}

fn finite(value: f64) -> bool { value.is_finite() }

/// Total transition: every `(state, event)` returns a state or a rejection.
pub fn transition(state: PlaybackState, event: PlaybackEvent) -> Result<PlaybackState, String> {
    match event {
        PlaybackEvent::Advance { dt, speed, duration, loop_enabled } => {
            if !finite(dt) || !finite(speed) || !finite(duration) || dt < 0.0 || speed < 0.0 {
                return Err("camera path dt and speed must be finite and non-negative".to_string());
            }
            if loop_enabled {
                let time = if duration > 0.0 {
                    (state.time + speed * dt) % duration
                } else {
                    state.time
                };
                Ok(PlaybackState { time, done: false })
            } else {
                let time = duration.min(state.time + speed * dt);
                Ok(PlaybackState { time, done: time >= duration })
            }
        }
        PlaybackEvent::Seek { time, duration, loop_enabled } => {
            if !finite(time) || !finite(duration) || time < 0.0 {
                return Err("camera path time must be finite and non-negative".to_string());
            }
            let moment = if loop_enabled {
                if duration > 0.0 { time % duration } else { time }
            } else {
                duration.min(time)
            };
            Ok(PlaybackState {
                done: !loop_enabled && moment >= duration,
                time: moment,
            })
        }
        PlaybackEvent::Reset => Ok(PlaybackState { time: 0.0, done: false }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_is_total() {
        let state = PlaybackState { time: 1.0, done: false };
        for event in [
            PlaybackEvent::Advance { dt: 0.1, speed: 1.0, duration: 2.0, loop_enabled: false },
            PlaybackEvent::Seek { time: 0.5, duration: 2.0, loop_enabled: false },
            PlaybackEvent::Reset,
        ] {
            let _ = transition(state, event);
        }
    }
}
