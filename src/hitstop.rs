//! Deterministic, CPU-only hitstop / time-freeze game feel with capped replayable events.
//!
//! A request freezes time for a bounded number of fixed ticks. Freeze progress is
//! advanced one tick per `step` call so two runtimes fed the same requests and
//! steps produce bit-identical reports and JSON state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One immutable record in the retained hitstop event stream.
#[derive(Debug, Clone, PartialEq)]
pub struct HitstopEvent {
    pub tick: u64,
    pub strength: f64,
    pub frames: u32,
}

impl HitstopEvent {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "strength": self.strength, "frames": self.frames})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("hitstop event needs a tick"))?;
        let strength = value.get("strength").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("hitstop event needs a strength"))?;
        if !strength.is_finite() || strength <= 0.0 {
            return Err(KeystoneError::invalid("hitstop event strength must be positive and finite"));
        }
        let frames = value.get("frames").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("hitstop event needs frames"))?;
        let frames = u32::try_from(frames)
            .map_err(|_| KeystoneError::invalid("hitstop event frames is too large"))?;
        if frames == 0 {
            return Err(KeystoneError::invalid("hitstop event frames must be positive"));
        }
        Ok(Self { tick, strength, frames })
    }
}

/// Fixed capacities and the timescale applied while a freeze is active.
#[derive(Debug, Clone, PartialEq)]
pub struct HitstopSettings {
    pub max_events: usize,
    pub max_frames: u32,
    pub timescale: f64,
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("hitstop settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("hitstop {key} is too large")))
}

fn u32_field(value: &Value, key: &str) -> Result<u32> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("hitstop settings need {key}")))?;
    u32::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("hitstop {key} is too large")))
}

impl HitstopSettings {
    pub fn new(max_events: usize, max_frames: u32, timescale: f64) -> Result<Self> {
        if max_events == 0 || max_frames == 0 {
            return Err(KeystoneError::invalid("hitstop capacities must be positive"));
        }
        if !timescale.is_finite() || !(0.0..=1.0).contains(&timescale) {
            return Err(KeystoneError::invalid("hitstop timescale must be in 0..=1"));
        }
        Ok(Self { max_events, max_frames, timescale })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_events": self.max_events,
            "max_frames": self.max_frames,
            "timescale": self.timescale,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_events = usize_field(value, "max_events")?;
        let max_frames = u32_field(value, "max_frames")?;
        let timescale = value.get("timescale").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("hitstop settings need timescale"))?;
        Self::new(max_events, max_frames, timescale)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// Fixed-step hitstop state. Freezes advance by exactly one tick per `step`.
pub struct HitstopRuntime {
    settings: HitstopSettings,
    remaining: u32,
    events: Vec<HitstopEvent>,
    tick: u64,
}

impl HitstopRuntime {
    pub fn new(settings: HitstopSettings) -> Self {
        Self { settings, remaining: 0, events: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &HitstopSettings { &self.settings }

    pub fn remaining(&self) -> u32 { self.remaining }

    pub fn events(&self) -> &[HitstopEvent] { &self.events }

    pub fn active(&self) -> bool { self.remaining > 0 }

    /// Request a freeze. Overlapping requests are ignored rather than stacked.
    pub fn request(&mut self, strength: f64, frames: u32) -> Result<bool> {
        if !strength.is_finite() || strength <= 0.0 {
            return Err(KeystoneError::invalid("hitstop strength must be positive and finite"));
        }
        if frames == 0 {
            return Err(KeystoneError::invalid("hitstop frames must be positive"));
        }
        if self.active() {
            return Ok(false);
        }
        self.remaining = frames.min(self.settings.max_frames);
        if self.events.len() >= self.settings.max_events {
            self.events.remove(0);
        }
        self.events.push(HitstopEvent { tick: self.tick, strength, frames: self.remaining });
        Ok(true)
    }

    /// Advance one fixed tick, decrementing an active freeze by one frame.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("hitstop step must be positive and finite"));
        }
        if self.remaining > 0 {
            self.remaining -= 1;
        }
        self.tick += 1;
        Ok(self.report())
    }

    /// Timescale for the current frame: frozen frames run at the configured scale.
    pub fn scale(&self) -> f64 {
        if self.active() { self.settings.timescale } else { 1.0 }
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "remaining": self.remaining,
            "active": self.active(),
            "events": self.events.len(),
            "scale": self.scale(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "remaining": self.remaining,
            "events": self.events.iter().map(HitstopEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("hitstop state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported hitstop schema: {schema}")));
        }
        let settings = HitstopSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("hitstop state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        let remaining = value.get("remaining").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("hitstop state needs remaining"))?;
        runtime.remaining = u32::try_from(remaining)
            .map_err(|_| KeystoneError::invalid("hitstop remaining is too large"))?;
        if runtime.remaining > runtime.settings.max_frames {
            return Err(KeystoneError::invalid("hitstop remaining exceeds capacity"));
        }
        if let Some(entries) = value.get("events").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_events {
                return Err(KeystoneError::invalid("hitstop event history exceeds capacity"));
            }
            for entry in entries {
                let event = HitstopEvent::from_json(entry)?;
                if event.frames > runtime.settings.max_frames {
                    return Err(KeystoneError::invalid("hitstop event frames exceed capacity"));
                }
                runtime.events.push(event);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("hitstop state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_timescale() {
        assert!(HitstopSettings::new(4, 8, -0.1).is_err());
        assert!(HitstopSettings::new(4, 8, 1.1).is_err());
        assert!(HitstopSettings::new(4, 8, f64::NAN).is_err());
        assert!(HitstopSettings::new(4, 8, f64::INFINITY).is_err());
        assert!(HitstopSettings::new(0, 8, 0.5).is_err());
        assert!(HitstopSettings::new(4, 0, 0.5).is_err());
        assert!(HitstopSettings::new(4, 8, 0.0).is_ok());
        assert!(HitstopSettings::new(4, 8, 1.0).is_ok());
    }

    #[test]
    fn request_while_active_is_ignored() {
        let mut runtime = HitstopRuntime::new(HitstopSettings::new(4, 8, 0.1).unwrap());
        assert!(runtime.request(0.5, 3).unwrap());
        assert_eq!(runtime.remaining(), 3);
        assert!(runtime.active());
        assert!(!runtime.request(0.9, 2).unwrap());
        assert_eq!(runtime.remaining(), 3);
        assert_eq!(runtime.events().len(), 1);
        for _ in 0..3 { runtime.step(1.0).unwrap(); }
        assert!(!runtime.active());
        assert!(runtime.request(0.9, 2).unwrap());
        assert_eq!(runtime.events().len(), 2);
    }
}
