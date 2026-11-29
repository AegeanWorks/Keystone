//! Deterministic filmic tone mapping with replayable LUT state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Tone-mapping curve family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToneCurve {
    Reinhard,
    Filmic,
    Aces,
}

impl ToneCurve {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Reinhard => "reinhard", Self::Filmic => "filmic", Self::Aces => "aces" }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "reinhard" => Ok(Self::Reinhard), "filmic" => Ok(Self::Filmic),
            "aces" => Ok(Self::Aces),
            other => Err(KeystoneError::invalid(format!("unknown tone curve: {other}"))),
        }
    }

    pub fn code(&self) -> u32 {
        match self { Self::Reinhard => 0, Self::Filmic => 1, Self::Aces => 2 }
    }

    fn map(&self, value: f64) -> f64 {
        match self {
            Self::Reinhard => value / (1.0 + value),
            Self::Filmic => value * (2.51 * value + 0.03)
                / (value * (2.43 * value + 0.59) + 0.14),
            Self::Aces => value * (0.6 * value + 0.2)
                / (value * (0.9 * value + 0.3) + 0.15),
        }
    }
}

/// Serializable tone-mapping settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ToneSettings {
    pub bins: usize,
    pub exposure: f64,
    pub key: f64,
    pub gamma: f64,
    pub curve: ToneCurve,
}

impl ToneSettings {
    pub fn new(
        bins: usize, exposure: f64, key: f64, gamma: f64, curve: ToneCurve,
    ) -> Result<Self> {
        if bins < 2 || !exposure.is_finite() || exposure < 0.0
            || !key.is_finite() || key <= 0.0
            || !gamma.is_finite() || gamma <= 0.0 {
            return Err(KeystoneError::invalid("tone-mapping settings are invalid"));
        }
        Ok(Self { bins, exposure, key, gamma, curve })
    }

    pub fn to_json(&self) -> Value {
        json!({"bins": self.bins, "exposure": self.exposure, "key": self.key,
            "gamma": self.gamma, "curve": self.curve.as_str()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("bins").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("exposure").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("key").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("gamma").and_then(Value::as_f64).unwrap_or(f64::NAN),
            ToneCurve::from_str(value.get("curve").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("tone curve is required"))?)?,
        )
    }

    pub fn report(&self) -> Value {
        json!({"bins": self.bins, "curve": self.curve.as_str(), "exposure": self.exposure})
    }
}

/// Fixed-step tone-mapping LUT with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct ToneRuntime {
    settings: ToneSettings,
    exposure: f64,
    lut: Vec<f32>,
    tick: u64,
}

impl ToneRuntime {
    pub fn new(settings: ToneSettings) -> Result<Self> {
        let exposure = settings.exposure;
        let mut runtime = Self { settings, exposure, lut: Vec::new(), tick: 0 };
        runtime.rebuild()?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &ToneSettings { &self.settings }
    pub fn lut(&self) -> &[f32] { &self.lut }
    pub fn exposure(&self) -> f64 { self.exposure }

    fn rebuild(&mut self) -> Result<()> {
        let s = &self.settings;
        if !self.exposure.is_finite() || self.exposure < 0.0 {
            return Err(KeystoneError::invalid("tone exposure must be finite and non-negative"));
        }
        self.lut = (0..s.bins)
            .map(|index| {
                let hdr = index as f64 / (s.bins - 1) as f64 * 4.0;
                let mapped = s.curve.map(hdr * self.exposure * s.key);
                mapped.powf(1.0 / s.gamma).clamp(0.0, 1.0) as f32
            })
            .collect();
        Ok(())
    }

    pub fn step(&mut self, exposure: f64) -> Result<Value> {
        if !exposure.is_finite() || exposure < 0.0 {
            return Err(KeystoneError::invalid("tone exposure must be finite and non-negative"));
        }
        self.exposure = exposure;
        self.rebuild()?;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "exposure": self.exposure, "lut": self.lut, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ToneSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("tone settings required"))?)?;
        let exposure = value.get("exposure").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let mut runtime = Self::new(settings)?;
        runtime.step(exposure)?;
        if let Some(lut) = value.get("lut").and_then(Value::as_array) {
            if lut.len() != runtime.lut.len() {
                return Err(KeystoneError::invalid("tone LUT has wrong size"));
            }
            for (index, entry) in lut.iter().enumerate() {
                runtime.lut[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("tone LUT must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "curve": self.settings.curve.as_str(),
            "bins": self.lut.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_exposure() {
        let mut runtime = ToneRuntime::new(
            ToneSettings::new(16, 1.0, 1.0, 2.2, ToneCurve::Filmic).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_unknown_curve() {
        assert!(ToneCurve::from_str("invalid").is_err());
    }
}
