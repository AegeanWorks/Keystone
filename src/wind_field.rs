//! Deterministic wind field with replayable time evolution.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable wind-field settings.
#[derive(Debug, Clone, PartialEq)]
pub struct WindSettings {
    pub width: usize,
    pub height: usize,
    pub strength: f64,
    pub frequency: f64,
}

impl WindSettings {
    pub fn new(width: usize, height: usize, strength: f64, frequency: f64) -> Result<Self> {
        if width == 0 || height == 0 || !strength.is_finite() || strength < 0.0
            || !frequency.is_finite() || frequency <= 0.0 {
            return Err(KeystoneError::invalid("wind settings are invalid"));
        }
        Ok(Self { width, height, strength, frequency })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "strength": self.strength, "frequency": self.frequency})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("strength").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("frequency").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "strength": self.strength})
    }
}

/// Fixed-step wind vector field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct WindRuntime {
    settings: WindSettings,
    time: f64,
    vectors: Vec<(f32, f32)>,
    tick: u64,
}

impl WindRuntime {
    pub fn new(settings: WindSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, time: 0.0, vectors: vec![(0.0, 0.0); texels], tick: 0 })
    }

    pub fn settings(&self) -> &WindSettings { &self.settings }
    pub fn vectors(&self) -> &[(f32, f32)] { &self.vectors }
    pub fn time(&self) -> f64 { self.time }

    pub fn step(&mut self, time: f64) -> Result<Value> {
        if !time.is_finite() {
            return Err(KeystoneError::invalid("wind time must be finite"));
        }
        let s = &self.settings;
        let tau = std::f64::consts::TAU;
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64 * s.frequency * tau;
                let v = y as f64 / s.height as f64 * s.frequency * tau;
                self.vectors[y * s.width + x] = (
                    (s.strength * ((u + time).sin() * 0.5 + (v - time).cos() * 0.3)) as f32,
                    (s.strength * ((u - time).cos() * 0.4 + (v + time).sin() * 0.6)) as f32,
                );
            }
        }
        self.time = time;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(), "time": self.time,
            "vectors": self.vectors.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
            "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = WindSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("wind settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        runtime.step(time)?;
        if let Some(vectors) = value.get("vectors").and_then(Value::as_array) {
            if vectors.len() != runtime.vectors.len() {
                return Err(KeystoneError::invalid("wind vector array has wrong size"));
            }
            for (index, entry) in vectors.iter().enumerate() {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("wind vector must be a pair"))?;
                if pair.len() != 2 { return Err(KeystoneError::invalid("wind vector needs two axes")); }
                runtime.vectors[index] = (
                    pair[0].as_f64().unwrap_or(0.0) as f32,
                    pair[1].as_f64().unwrap_or(0.0) as f32,
                );
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "time": self.time,
            "strength": self.settings.strength, "texels": self.vectors.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_nonfinite_time() {
        let mut runtime = WindRuntime::new(WindSettings::new(4, 4, 1.0, 1.0).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_zero_frequency() {
        assert!(WindSettings::new(4, 4, 1.0, 0.0).is_err());
    }
}
