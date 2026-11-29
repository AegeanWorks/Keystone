//! Deterministic sidechain ducking: a threshold-triggered, hold-gated gain
//! envelope, distinct from the compressor/limiter in `audio_dynamics`.
//!
//! All math is `f64` and self-contained: no device, no audio backend, no GPU
//! path. The same settings and detector sequence always produce the same frames.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable sidechain-ducking settings.
#[derive(Debug, Clone, PartialEq)]
pub struct DuckSettings {
    pub threshold_db: f64,
    pub reduction_db: f64,
    pub attack_frames: usize,
    pub release_frames: usize,
    pub hold_frames: usize,
}

impl DuckSettings {
    pub fn new(
        threshold_db: f64,
        reduction_db: f64,
        attack_frames: usize,
        release_frames: usize,
        hold_frames: usize,
    ) -> Result<Self> {
        if !threshold_db.is_finite() {
            return Err(KeystoneError::invalid("ducking threshold must be finite"));
        }
        if !reduction_db.is_finite() || !(-60.0..=0.0).contains(&reduction_db) {
            return Err(KeystoneError::invalid("ducking reduction must be within [-60, 0]"));
        }
        if attack_frames < 1 {
            return Err(KeystoneError::invalid("ducking attack must be at least one frame"));
        }
        if release_frames < 1 {
            return Err(KeystoneError::invalid("ducking release must be at least one frame"));
        }
        // hold_frames is unsigned, so hold >= 0 is always satisfied.
        Ok(Self { threshold_db, reduction_db, attack_frames, release_frames, hold_frames })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "threshold_db": self.threshold_db,
            "reduction_db": self.reduction_db,
            "attack_frames": self.attack_frames,
            "release_frames": self.release_frames,
            "hold_frames": self.hold_frames,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("ducking settings must be numeric"))
        };
        let frames = |key: &str| -> Result<usize> {
            value.get(key).and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| KeystoneError::invalid("ducking frame counts must be integers"))
        };
        Self::new(
            number("threshold_db")?,
            number("reduction_db")?,
            frames("attack_frames")?,
            frames("release_frames")?,
            frames("hold_frames")?,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "threshold_db": self.threshold_db,
            "reduction_db": self.reduction_db,
            "attack_frames": self.attack_frames,
        })
    }
}

/// One deterministic ducking decision for a single detector frame.
#[derive(Debug, Clone, PartialEq)]
pub struct DuckFrame {
    pub detector_db: f64,
    pub gain_db: f64,
    pub ducking: bool,
}

/// Fixed-step ducking runtime holding the smoothed reduction envelope.
#[derive(Debug, Clone)]
pub struct DuckRuntime {
    settings: DuckSettings,
    envelope_db: f64,
    hold: usize,
    tick: u64,
}

impl DuckRuntime {
    pub fn new(settings: DuckSettings) -> Result<Self> {
        Ok(Self { settings, envelope_db: 0.0, hold: 0, tick: 0 })
    }

    pub fn settings(&self) -> &DuckSettings { &self.settings }
    pub fn envelope_db(&self) -> f64 { self.envelope_db }

    pub fn process(&mut self, detector_db: f64) -> Result<DuckFrame> {
        if !detector_db.is_finite() {
            return Err(KeystoneError::invalid("ducking detector must be finite"));
        }
        let target = if detector_db > self.settings.threshold_db {
            self.settings.reduction_db
        } else {
            0.0
        };
        if target < self.envelope_db && self.hold == 0 {
            self.envelope_db += (target - self.envelope_db) / self.settings.attack_frames as f64;
            self.hold = self.settings.hold_frames;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.envelope_db += (target - self.envelope_db) / self.settings.release_frames as f64;
        }
        let gain_db = self.envelope_db;
        Ok(DuckFrame {
            detector_db,
            gain_db,
            ducking: gain_db < -0.1,
        })
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("ducking step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "envelope_db": self.envelope_db,
            "hold": self.hold,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = DuckSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("ducking runtime needs settings"))?,
        )?;
        let envelope_db = value.get("envelope_db").and_then(Value::as_f64).unwrap_or(0.0);
        if !envelope_db.is_finite() {
            return Err(KeystoneError::invalid("ducking envelope must be finite"));
        }
        let hold = value.get("hold").and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(0);
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, envelope_db, hold, tick })
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "envelope_db": self.envelope_db,
            "ducking": self.envelope_db < -0.1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_reduction() {
        assert!(DuckSettings::new(-12.0, 0.5, 16, 128, 8).is_err());
        assert!(DuckSettings::new(-12.0, -61.0, 16, 128, 8).is_err());
        assert!(DuckSettings::new(-12.0, f64::NAN, 16, 128, 8).is_err());
        assert!(DuckSettings::new(f64::NAN, -6.0, 16, 128, 8).is_err());
        assert!(DuckSettings::new(-12.0, -6.0, 0, 128, 8).is_err());
        assert!(DuckSettings::new(-12.0, -6.0, 16, 0, 8).is_err());
        assert_eq!(DuckSettings::new(-12.0, -6.0, 16, 128, 8).unwrap().reduction_db, -6.0);
    }

    #[test]
    fn loud_detector_ducks() {
        let mut runtime = DuckRuntime::new(
            DuckSettings::new(-12.0, -6.0, 16, 128, 8).unwrap(),
        ).unwrap();
        let frame = runtime.process(0.0).unwrap();
        assert_eq!(frame.detector_db, 0.0);
        assert!(frame.gain_db < 0.0);
        assert!(frame.ducking);
        // Hold freezes the envelope while the detector is quiet.
        assert!(runtime.process(-40.0).unwrap().gain_db >= frame.gain_db);
        assert!(runtime.step(f64::NAN).is_err());
    }
}
