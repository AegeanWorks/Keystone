//! Deterministic volumetric cloud density with replayable settings.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable volumetric cloud settings.
#[derive(Debug, Clone, PartialEq)]
pub struct CloudSettings {
    pub width: usize,
    pub height: usize,
    pub coverage: f64,
    pub density: f64,
}

impl CloudSettings {
    pub fn new(width: usize, height: usize, coverage: f64, density: f64) -> Result<Self> {
        if width == 0 || height == 0 || !coverage.is_finite() || !(0.0..=1.0).contains(&coverage)
            || !density.is_finite() || density < 0.0 {
            return Err(KeystoneError::invalid("cloud settings are invalid"));
        }
        Ok(Self { width, height, coverage, density })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "coverage": self.coverage, "density": self.density})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("coverage").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("density").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "coverage": self.coverage})
    }
}

/// Fixed-step cloud density field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct CloudRuntime {
    settings: CloudSettings,
    time: f64,
    density: Vec<f32>,
    tick: u64,
}

impl CloudRuntime {
    pub fn new(settings: CloudSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, time: 0.0, density: vec![0.0; texels], tick: 0 })
    }

    pub fn settings(&self) -> &CloudSettings { &self.settings }
    pub fn density(&self) -> &[f32] { &self.density }
    pub fn time(&self) -> f64 { self.time }

    pub fn step(&mut self, time: f64) -> Result<Value> {
        if !time.is_finite() {
            return Err(KeystoneError::invalid("cloud time must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64;
                let v = y as f64 / s.height as f64;
                let raw = 0.5
                    + 0.25 * (u * 3.0 + time).sin() * (v * 2.0 - time).cos()
                    + 0.25 * (u * 7.0 - v * 5.0 + time * 0.5).sin();
                self.density[y * s.width + x] =
                    ((raw - (1.0 - s.coverage)) * s.density * 2.0).clamp(0.0, 1.0) as f32;
            }
        }
        self.time = time;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(), "time": self.time,
            "density": self.density, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = CloudSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("cloud settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        runtime.step(time)?;
        if let Some(density) = value.get("density").and_then(Value::as_array) {
            if density.len() != runtime.density.len() {
                return Err(KeystoneError::invalid("cloud density has wrong size"));
            }
            for (index, entry) in density.iter().enumerate() {
                runtime.density[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cloud density must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "coverage": self.settings.coverage,
            "time": self.time, "texels": self.density.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_nonfinite_time() {
        let mut runtime = CloudRuntime::new(CloudSettings::new(4, 4, 0.6, 1.2).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_coverage_out_of_range() {
        assert!(CloudSettings::new(4, 4, 1.5, 1.2).is_err());
    }
}
