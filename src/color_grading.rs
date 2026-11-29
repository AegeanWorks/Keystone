//! Deterministic color grading with replayable per-channel LUT.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable color-grading settings.
#[derive(Debug, Clone, PartialEq)]
pub struct GradingSettings {
    pub bins: usize,
    pub lift: f64,
    pub gamma: f64,
    pub gain: f64,
    pub saturation: f64,
}

impl GradingSettings {
    pub fn new(
        bins: usize, lift: f64, gamma: f64, gain: f64, saturation: f64,
    ) -> Result<Self> {
        if bins < 2 || !lift.is_finite() || !gamma.is_finite() || gamma <= 0.0
            || !gain.is_finite() || gain < 0.0 || !saturation.is_finite() || saturation < 0.0 {
            return Err(KeystoneError::invalid("color-grading settings are invalid"));
        }
        Ok(Self { bins, lift, gamma, gain, saturation })
    }

    pub fn to_json(&self) -> Value {
        json!({"bins": self.bins, "lift": self.lift, "gamma": self.gamma,
            "gain": self.gain, "saturation": self.saturation})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("bins").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("lift").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("gamma").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("gain").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("saturation").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"bins": self.bins, "gamma": self.gamma, "saturation": self.saturation})
    }
}

/// Fixed-step grading LUT with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct GradingRuntime {
    settings: GradingSettings,
    lift: f64,
    lut: Vec<f32>,
    tick: u64,
}

impl GradingRuntime {
    pub fn new(settings: GradingSettings) -> Result<Self> {
        let lift = settings.lift;
        let mut runtime = Self { settings, lift, lut: Vec::new(), tick: 0 };
        runtime.rebuild()?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &GradingSettings { &self.settings }
    pub fn lut(&self) -> &[f32] { &self.lut }
    pub fn lift(&self) -> f64 { self.lift }

    fn rebuild(&mut self) -> Result<()> {
        if !self.lift.is_finite() {
            return Err(KeystoneError::invalid("grading lift must be finite"));
        }
        let s = &self.settings;
        self.lut = (0..s.bins * 3)
            .map(|index| {
                let channel = index / s.bins;
                let bin = index % s.bins;
                let x = bin as f64 / (s.bins - 1) as f64;
                let channel_lift = self.lift * (1.0 - channel as f64 * 0.5);
                ((x + channel_lift) * s.gain).max(0.0).powf(1.0 / s.gamma).clamp(0.0, 1.0) as f32
            })
            .collect();
        Ok(())
    }

    pub fn step(&mut self, lift: f64) -> Result<Value> {
        if !lift.is_finite() {
            return Err(KeystoneError::invalid("grading lift must be finite"));
        }
        self.lift = lift;
        self.rebuild()?;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(), "lift": self.lift,
            "lut": self.lut, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = GradingSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("grading settings required"))?)?;
        let lift = value.get("lift").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let mut runtime = Self::new(settings)?;
        runtime.step(lift)?;
        if let Some(lut) = value.get("lut").and_then(Value::as_array) {
            if lut.len() != runtime.lut.len() {
                return Err(KeystoneError::invalid("grading LUT has wrong size"));
            }
            for (index, entry) in lut.iter().enumerate() {
                runtime.lut[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("grading LUT must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "bins": self.settings.bins,
            "gamma": self.settings.gamma, "lift": self.lift})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_lift() {
        let mut runtime = GradingRuntime::new(
            GradingSettings::new(16, 0.05, 1.1, 0.9, 1.2).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_zero_gamma() {
        assert!(GradingSettings::new(16, 0.05, 0.0, 0.9, 1.2).is_err());
    }
}
