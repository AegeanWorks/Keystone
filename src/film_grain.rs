//! Deterministic film grain with replayable noise state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable film-grain settings.
#[derive(Debug, Clone, PartialEq)]
pub struct GrainSettings {
    pub width: usize,
    pub height: usize,
    pub intensity: f64,
    pub monochrome: bool,
    pub seed: u64,
}

impl GrainSettings {
    pub fn new(width: usize, height: usize, intensity: f64, monochrome: bool, seed: u64) -> Result<Self> {
        if width == 0 || height == 0 || !intensity.is_finite() || intensity < 0.0 {
            return Err(KeystoneError::invalid("film-grain settings are invalid"));
        }
        Ok(Self { width, height, intensity, monochrome, seed })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "intensity": self.intensity,
            "monochrome": self.monochrome, "seed": self.seed})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("monochrome").and_then(Value::as_bool).unwrap_or(false),
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "seed": self.seed})
    }
}

/// Fixed-step deterministic grain noise field.
#[derive(Debug, Clone, PartialEq)]
pub struct GrainRuntime {
    settings: GrainSettings,
    seed: u64,
    noise: Vec<f32>,
    tick: u64,
}

impl GrainRuntime {
    pub fn new(settings: GrainSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        let seed = settings.seed;
        let mut runtime = Self { settings, seed, noise: vec![0.0; texels], tick: 0 };
        runtime.rebuild()?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &GrainSettings { &self.settings }
    pub fn noise(&self) -> &[f32] { &self.noise }
    pub fn seed(&self) -> u64 { self.seed }

    fn rebuild(&mut self) -> Result<()> {
        for (index, value) in self.noise.iter_mut().enumerate() {
            let mixed = self.seed ^ (index as u64).wrapping_mul(0x9E3779B97F4A7C15);
            let state = mixed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *value = ((state >> 33) as f64 / 2147483648.0).clamp(0.0, 1.0) as f32;
        }
        Ok(())
    }

    pub fn step(&mut self, seed: u64) -> Result<Value> {
        self.seed = seed;
        self.rebuild()?;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "seed": self.seed, "noise": self.noise, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = GrainSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("grain settings required"))?)?;
        let seed = value.get("seed").and_then(Value::as_u64).unwrap_or(0);
        let mut runtime = Self::new(settings)?;
        runtime.step(seed)?;
        if let Some(noise) = value.get("noise").and_then(Value::as_array) {
            if noise.len() != runtime.noise.len() {
                return Err(KeystoneError::invalid("grain noise has wrong size"));
            }
            for (index, entry) in noise.iter().enumerate() {
                runtime.noise[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("grain noise must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "seed": self.seed,
            "texels": self.noise.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_dimensions() {
        assert!(GrainSettings::new(0, 4, 0.3, true, 7).is_err());
    }

    #[test]
    fn noise_is_deterministic() {
        let first = GrainRuntime::new(GrainSettings::new(4, 4, 0.3, true, 7).unwrap()).unwrap();
        let second = GrainRuntime::new(GrainSettings::new(4, 4, 0.3, true, 7).unwrap()).unwrap();
        assert_eq!(first.noise(), second.noise());
    }
}
