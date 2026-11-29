//! Deterministic audio dynamics: a feed-forward compressor/limiter with a
//! soft knee and fixed-frame attack/release smoothing.
//!
//! All math is `f64` and self-contained: no device, no audio backend, no GPU
//! path. The same settings and sample buffer always produce the same output.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable compressor/limiter settings.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicsSettings {
    pub threshold_db: f64,
    pub ratio: f64,
    pub knee_db: f64,
    pub attack_frames: usize,
    pub release_frames: usize,
    pub makeup_db: f64,
    pub ceiling_db: f64,
}

impl DynamicsSettings {
    pub fn new(
        threshold_db: f64,
        ratio: f64,
        knee_db: f64,
        attack_frames: usize,
        release_frames: usize,
        makeup_db: f64,
        ceiling_db: f64,
    ) -> Result<Self> {
        if !threshold_db.is_finite() {
            return Err(KeystoneError::invalid("dynamics threshold must be finite"));
        }
        if !ratio.is_finite() || !(1.0..=20.0).contains(&ratio) {
            return Err(KeystoneError::invalid("dynamics ratio must be within [1, 20]"));
        }
        if !knee_db.is_finite() || knee_db < 0.0 {
            return Err(KeystoneError::invalid("dynamics knee must be non-negative and finite"));
        }
        if attack_frames == 0 {
            return Err(KeystoneError::invalid("dynamics attack must be at least one frame"));
        }
        if release_frames == 0 {
            return Err(KeystoneError::invalid("dynamics release must be at least one frame"));
        }
        if !makeup_db.is_finite() {
            return Err(KeystoneError::invalid("dynamics makeup gain must be finite"));
        }
        if !ceiling_db.is_finite() || ceiling_db > 0.0 {
            return Err(KeystoneError::invalid("dynamics ceiling must be finite and non-positive"));
        }
        Ok(Self {
            threshold_db, ratio, knee_db, attack_frames, release_frames, makeup_db, ceiling_db,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "threshold_db": self.threshold_db,
            "ratio": self.ratio,
            "knee_db": self.knee_db,
            "attack_frames": self.attack_frames,
            "release_frames": self.release_frames,
            "makeup_db": self.makeup_db,
            "ceiling_db": self.ceiling_db,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("dynamics settings must be numeric"))
        };
        let frames = |key: &str| -> Result<usize> {
            value.get(key).and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| KeystoneError::invalid("dynamics frame counts must be integers"))
        };
        Self::new(
            number("threshold_db")?,
            number("ratio")?,
            number("knee_db")?,
            frames("attack_frames")?,
            frames("release_frames")?,
            number("makeup_db")?,
            number("ceiling_db")?,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "threshold_db": self.threshold_db,
            "ratio": self.ratio,
            "knee_db": self.knee_db,
        })
    }
}

/// Per-sample detector and gain details.
#[derive(Debug, Clone, PartialEq)]
pub struct GainReduction {
    pub detector_db: f64,
    pub gain_db: f64,
    pub reduction_db: f64,
}

/// Fixed-step runtime holding the smoothed reduction envelope.
#[derive(Debug, Clone)]
pub struct DynamicsRuntime {
    settings: DynamicsSettings,
    envelope_db: f64,
    tick: u64,
}

impl DynamicsRuntime {
    pub fn new(settings: DynamicsSettings) -> Result<Self> {
        Ok(Self { settings, envelope_db: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &DynamicsSettings { &self.settings }
    pub fn envelope_db(&self) -> f64 { self.envelope_db }

    pub fn process(&mut self, samples: &[f64]) -> Result<(Vec<f64>, Vec<GainReduction>)> {
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err(KeystoneError::invalid("dynamics input samples must be finite"));
        }
        let threshold = self.settings.threshold_db;
        let knee = self.settings.knee_db;
        let half_knee = knee / 2.0;
        let slope = 1.0 - 1.0 / self.settings.ratio;
        let ceiling = 10f64.powf(self.settings.ceiling_db / 20.0);
        let mut output = Vec::with_capacity(samples.len());
        let mut reductions = Vec::with_capacity(samples.len());
        for &sample in samples {
            let detector_db = 20.0 * sample.abs().max(1e-9).log10();
            let reduction = if knee == 0.0 {
                if detector_db > threshold { slope * (detector_db - threshold) } else { 0.0 }
            } else if detector_db < threshold - half_knee {
                0.0
            } else if detector_db > threshold + half_knee {
                slope * (detector_db - threshold)
            } else {
                let above = detector_db - threshold + half_knee;
                slope * above * above / (2.0 * knee)
            };
            let frames = if reduction > self.envelope_db {
                self.settings.attack_frames
            } else {
                self.settings.release_frames
            };
            let coefficient = 1.0 - (-1.0 / frames as f64).exp();
            self.envelope_db += coefficient * (reduction - self.envelope_db);
            let gain_db = self.envelope_db + self.settings.makeup_db;
            let mut shaped = sample * 10f64.powf(gain_db / 20.0);
            shaped = shaped.clamp(-1.0, 1.0);
            shaped = shaped.clamp(-ceiling, ceiling);
            if shaped == 0.0 { shaped = 0.0; }
            output.push(shaped);
            reductions.push(GainReduction {
                detector_db, gain_db, reduction_db: self.envelope_db,
            });
        }
        Ok((output, reductions))
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("dynamics step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "envelope_db": self.envelope_db,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = DynamicsSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("dynamics runtime needs settings"))?,
        )?;
        let envelope_db = value.get("envelope_db").and_then(Value::as_f64).unwrap_or(0.0);
        if !envelope_db.is_finite() {
            return Err(KeystoneError::invalid("dynamics envelope must be finite"));
        }
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, envelope_db, tick })
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "envelope_db": self.envelope_db,
            "threshold_db": self.settings.threshold_db,
            "ratio": self.settings.ratio,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_ratio() {
        assert!(DynamicsSettings::new(-18.0, 0.5, 6.0, 16, 128, 6.0, 0.0).is_err());
        assert!(DynamicsSettings::new(-18.0, 21.0, 6.0, 16, 128, 6.0, 0.0).is_err());
        assert!(DynamicsSettings::new(-18.0, 4.0, 6.0, 16, 128, 6.0, 0.0).is_ok());
    }

    #[test]
    fn passthrough_when_ratio_one() {
        let mut runtime = DynamicsRuntime::new(
            DynamicsSettings::new(-18.0, 1.0, 0.0, 16, 128, 0.0, 0.0).unwrap(),
        ).unwrap();
        let input = [0.25, -0.5, 0.75, 0.0];
        let (output, reductions) = runtime.process(&input).unwrap();
        assert_eq!(output, input.to_vec());
        assert!(reductions.iter().all(|entry| entry.reduction_db == 0.0));
    }
}
