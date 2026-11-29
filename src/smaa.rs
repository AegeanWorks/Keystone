//! Deterministic subpixel edge detection with replayable state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable SMAA settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SmaaSettings {
    pub width: usize,
    pub height: usize,
    pub threshold: f64,
    pub search: usize,
}

impl SmaaSettings {
    pub fn new(width: usize, height: usize, threshold: f64, search: usize) -> Result<Self> {
        if width == 0 || height == 0 || !threshold.is_finite() || threshold < 0.0
            || search == 0 {
            return Err(KeystoneError::invalid("SMAA settings are invalid"));
        }
        Ok(Self { width, height, threshold, search })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "threshold": self.threshold, "search": self.search})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("threshold").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("search").and_then(Value::as_u64).unwrap_or(0) as usize,
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "threshold": self.threshold})
    }
}

/// Fixed-step edge field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct SmaaRuntime {
    settings: SmaaSettings,
    edges: Vec<f32>,
    tick: u64,
}

impl SmaaRuntime {
    pub fn new(settings: SmaaSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, edges: vec![0.0; texels], tick: 0 })
    }

    pub fn settings(&self) -> &SmaaSettings { &self.settings }
    pub fn edges(&self) -> &[f32] { &self.edges }

    fn luminance(x: usize, y: usize) -> f64 {
        0.5 + 0.4 * (x as f64 * 0.3).sin() * (y as f64 * 0.25).cos()
    }

    pub fn step(&mut self, threshold: f64) -> Result<Value> {
        if !threshold.is_finite() || threshold < 0.0 {
            return Err(KeystoneError::invalid("SMAA threshold must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let center = Self::luminance(x, y);
                let mut contrast = 0.0;
                for offset in 1..=s.search {
                    let nx = (x + offset).min(s.width - 1);
                    let ny = (y + offset).min(s.height - 1);
                    contrast += (center - Self::luminance(nx, y)).abs()
                        + (center - Self::luminance(x, ny)).abs();
                }
                let normalized = contrast / s.search as f64;
                self.edges[y * s.width + x] =
                    (normalized - threshold).clamp(0.0, 1.0) as f32;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "edges": self.edges, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = SmaaSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("SMAA settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(edges) = value.get("edges").and_then(Value::as_array) {
            if edges.len() != runtime.edges.len() {
                return Err(KeystoneError::invalid("SMAA edge array has wrong size"));
            }
            for (index, entry) in edges.iter().enumerate() {
                runtime.edges[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("SMAA edge must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "threshold": self.settings.threshold,
            "search": self.settings.search, "texels": self.edges.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_threshold() {
        let mut runtime = SmaaRuntime::new(
            SmaaSettings::new(4, 4, 0.2, 4).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_zero_search() {
        assert!(SmaaSettings::new(4, 4, 0.2, 0).is_err());
    }
}
