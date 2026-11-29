//! Deterministic planar reflection UV offsets with replayable state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable planar-reflection settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanarSettings {
    pub width: usize,
    pub height: usize,
    pub plane: f64,
    pub roughness: f64,
}

impl PlanarSettings {
    pub fn new(width: usize, height: usize, plane: f64, roughness: f64) -> Result<Self> {
        if width == 0 || height == 0 || !plane.is_finite()
            || !roughness.is_finite() || roughness < 0.0 {
            return Err(KeystoneError::invalid("planar-reflection settings are invalid"));
        }
        Ok(Self { width, height, plane, roughness })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "plane": self.plane, "roughness": self.roughness})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("plane").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("roughness").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "plane": self.plane})
    }
}

/// Fixed-step planar reflection offset field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanarRuntime {
    settings: PlanarSettings,
    plane: f64,
    offsets: Vec<(f32, f32)>,
    tick: u64,
}

impl PlanarRuntime {
    pub fn new(settings: PlanarSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        let plane = settings.plane;
        let mut runtime = Self { settings, plane, offsets: vec![(0.0, 0.0); texels], tick: 0 };
        runtime.step(plane)?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &PlanarSettings { &self.settings }
    pub fn offsets(&self) -> &[(f32, f32)] { &self.offsets }
    pub fn plane(&self) -> f64 { self.plane }

    pub fn step(&mut self, plane: f64) -> Result<Value> {
        if !plane.is_finite() {
            return Err(KeystoneError::invalid("reflection plane must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64;
                let v = y as f64 / s.height as f64;
                let distance = plane - v;
                let distortion = 1.0 + s.roughness * 0.25 * (u * 12.5663706).sin();
                self.offsets[y * s.width + x] = (
                    (distance * 0.5 * distortion) as f32,
                    (distance * 0.25 * (v * 6.2831853).cos()) as f32,
                );
            }
        }
        self.plane = plane;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(), "plane": self.plane,
            "offsets": self.offsets.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
            "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = PlanarSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("planar settings required"))?)?;
        let plane = value.get("plane").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let mut runtime = Self::new(settings)?;
        runtime.step(plane)?;
        if let Some(offsets) = value.get("offsets").and_then(Value::as_array) {
            if offsets.len() != runtime.offsets.len() {
                return Err(KeystoneError::invalid("planar offsets have wrong size"));
            }
            for (index, entry) in offsets.iter().enumerate() {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("planar offset must be a pair"))?;
                if pair.len() != 2 { return Err(KeystoneError::invalid("planar offset needs two axes")); }
                runtime.offsets[index] = (
                    pair[0].as_f64().unwrap_or(0.0) as f32,
                    pair[1].as_f64().unwrap_or(0.0) as f32,
                );
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "plane": self.plane,
            "roughness": self.settings.roughness, "texels": self.offsets.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_plane() {
        let mut runtime = PlanarRuntime::new(
            PlanarSettings::new(4, 4, 0.5, 0.8).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_negative_roughness() {
        assert!(PlanarSettings::new(4, 4, 0.5, -0.1).is_err());
    }
}
