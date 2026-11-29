//! Deterministic screen-space ambient occlusion with replayable depth sampling.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable ambient-occlusion settings.
#[derive(Debug, Clone, PartialEq)]
pub struct AoSettings {
    pub width: usize,
    pub height: usize,
    pub radius: f64,
    pub intensity: f64,
    pub bias: f64,
}

impl AoSettings {
    pub fn new(
        width: usize, height: usize, radius: f64, intensity: f64, bias: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !radius.is_finite() || radius <= 0.0
            || !intensity.is_finite() || intensity < 0.0
            || !bias.is_finite() || bias < 0.0 {
            return Err(KeystoneError::invalid("ambient-occlusion settings are invalid"));
        }
        Ok(Self { width, height, radius, intensity, bias })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "radius": self.radius,
            "intensity": self.intensity, "bias": self.bias})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("radius").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("bias").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "radius": self.radius})
    }
}

/// Fixed-step ambient-occlusion field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct AoRuntime {
    settings: AoSettings,
    depth: Vec<f32>,
    occlusion: Vec<f32>,
    tick: u64,
}

impl AoRuntime {
    pub fn new(settings: AoSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, depth: vec![0.0; texels], occlusion: vec![0.0; texels], tick: 0 })
    }

    pub fn settings(&self) -> &AoSettings { &self.settings }
    pub fn depth(&self) -> &[f32] { &self.depth }
    pub fn occlusion(&self) -> &[f32] { &self.occlusion }

    pub fn step(&mut self, depth: &[f32]) -> Result<Value> {
        let expected = self.settings.width * self.settings.height;
        if depth.len() != expected || depth.iter().any(|value| !value.is_finite() || *value < 0.0) {
            return Err(KeystoneError::invalid("AO depth must be finite, non-negative and sized"));
        }
        let s = &self.settings;
        self.depth = depth.to_vec();
        for y in 0..s.height {
            for x in 0..s.width {
                let index = y * s.width + x;
                let center = depth[index] as f64;
                let mut total = 0.0;
                for step in 1..=3 {
                    let radius = s.radius * step as f64 / 3.0;
                    for angle in 0..4 {
                        let radians = angle as f64 * std::f64::consts::FRAC_PI_2;
                        let dx = (radians.cos() * radius).round() as isize;
                        let dy = (radians.sin() * radius).round() as isize;
                        let nx = (x as isize + dx).clamp(0, s.width as isize - 1) as usize;
                        let ny = (y as isize + dy).clamp(0, s.height as isize - 1) as usize;
                        let delta = depth[ny * s.width + nx] as f64 - center;
                        let contribution = ((delta - s.bias) / s.radius.max(0.001)).clamp(0.0, 1.0);
                        total += contribution / step as f64;
                    }
                }
                self.occlusion[index] = (total / 12.0 * s.intensity).clamp(0.0, 1.0) as f32;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "depth": self.depth, "occlusion": self.occlusion, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = AoSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("AO settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        let restore = |key: &str, target: &mut Vec<f32>| -> Result<()> {
            if let Some(values) = value.get(key).and_then(Value::as_array) {
                if values.len() != target.len() {
                    return Err(KeystoneError::invalid("AO field array has wrong size"));
                }
                for (index, entry) in values.iter().enumerate() {
                    target[index] = entry.as_f64()
                        .ok_or_else(|| KeystoneError::invalid("AO field must be numeric"))? as f32;
                }
            }
            Ok(())
        };
        restore("depth", &mut runtime.depth)?;
        restore("occlusion", &mut runtime.occlusion)?;
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "radius": self.settings.radius,
            "texels": self.occlusion.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_depth() {
        let mut runtime = AoRuntime::new(AoSettings::new(4, 4, 2.0, 1.0, 0.5).unwrap()).unwrap();
        assert!(runtime.step(&[0.0]).is_err());
    }

    #[test]
    fn settings_reject_zero_radius() {
        assert!(AoSettings::new(4, 4, 0.0, 1.0, 0.5).is_err());
    }
}
