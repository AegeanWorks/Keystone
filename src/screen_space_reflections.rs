//! Deterministic screen-space reflection settings and ray results.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable SSR configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct SSRSettings {
    pub width: usize,
    pub height: usize,
    pub max_distance: usize,
    pub thickness: f64,
    pub roughness_cutoff: f64,
    pub intensity: f64,
}

impl SSRSettings {
    pub fn new(
        width: usize, height: usize, max_distance: usize,
        thickness: f64, roughness_cutoff: f64, intensity: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || max_distance == 0
            || !thickness.is_finite() || thickness <= 0.0
            || !roughness_cutoff.is_finite() || !(0.0..=1.0).contains(&roughness_cutoff)
            || !intensity.is_finite() || intensity < 0.0 {
            return Err(KeystoneError::invalid("SSR settings are invalid"));
        }
        Ok(Self { width, height, max_distance, thickness, roughness_cutoff, intensity })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "max_distance": self.max_distance, "thickness": self.thickness,
            "roughness_cutoff": self.roughness_cutoff, "intensity": self.intensity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("max_distance").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("thickness").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("roughness_cutoff").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "max_distance": self.max_distance, "intensity": self.intensity})
    }
}

/// Fixed-step SSR state with replayable screen-space ray results.
#[derive(Debug, Clone, PartialEq)]
pub struct SSRRuntime {
    settings: SSRSettings,
    hits: Vec<f32>,
    time: f64,
    tick: u64,
}

impl SSRRuntime {
    pub fn new(settings: SSRSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, hits: vec![0.0; texels], time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &SSRSettings { &self.settings }
    pub fn hits(&self) -> &[f32] { &self.hits }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("SSR step must be positive and finite"));
        }
        self.time += dt;
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64;
                let v = y as f64 / s.height as f64;
                let wave = 0.5 + 0.5 * (u * 12.0 + v * 8.0 + self.time * 0.5).sin();
                let falloff = (-v * 3.0).exp();
                let cutoff = if wave <= s.roughness_cutoff { 1.0 } else { 0.0 };
                self.hits[y * s.width + x] =
                    (s.intensity * falloff * wave * cutoff).max(0.0) as f32;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "hits": self.hits, "time": self.time, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = SSRSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("SSR settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(hits) = value.get("hits").and_then(Value::as_array) {
            if hits.len() != runtime.hits.len() {
                return Err(KeystoneError::invalid("SSR hit array has the wrong size"));
            }
            for (index, entry) in hits.iter().enumerate() {
                runtime.hits[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("SSR hit must be numeric"))? as f32;
            }
        }
        runtime.time = value.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "time": self.time,
            "width": self.settings.width, "height": self.settings.height,
            "max_distance": self.settings.max_distance, "texels": self.hits.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = SSRRuntime::new(SSRSettings::new(
            4, 4, 8, 0.5, 0.6, 0.8).unwrap()).unwrap();
        assert!(runtime.step(0.0).is_err());
    }

    #[test]
    fn settings_reject_bad_cutoff() {
        assert!(SSRSettings::new(4, 4, 8, 0.5, 2.0, 0.8).is_err());
    }
}
