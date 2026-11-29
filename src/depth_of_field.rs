//! Deterministic depth-of-field settings and circle-of-confusion field.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable depth-of-field configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct DofSettings {
    pub width: usize,
    pub height: usize,
    pub focus_distance: f64,
    pub aperture: f64,
    pub focal_length: f64,
}

impl DofSettings {
    pub fn new(
        width: usize, height: usize, focus_distance: f64, aperture: f64, focal_length: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !focus_distance.is_finite() || focus_distance <= 0.0
            || !aperture.is_finite() || aperture < 0.0
            || !focal_length.is_finite() || focal_length <= 0.0 {
            return Err(KeystoneError::invalid("depth-of-field settings are invalid"));
        }
        Ok(Self { width, height, focus_distance, aperture, focal_length })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "focus_distance": self.focus_distance, "aperture": self.aperture,
            "focal_length": self.focal_length})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("focus_distance").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("aperture").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("focal_length").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "focus_distance": self.focus_distance})
    }
}

/// Fixed-step circle-of-confusion field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct DofRuntime {
    settings: DofSettings,
    depth: Vec<f32>,
    coc: Vec<f32>,
    tick: u64,
}

impl DofRuntime {
    pub fn new(settings: DofSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, depth: vec![0.0; texels], coc: vec![0.0; texels], tick: 0 })
    }

    pub fn settings(&self) -> &DofSettings { &self.settings }
    pub fn coc(&self) -> &[f32] { &self.coc }
    pub fn depth(&self) -> &[f32] { &self.depth }

    pub fn step(&mut self, depth: &[f32]) -> Result<Value> {
        let expected = self.settings.width * self.settings.height;
        if depth.len() != expected || depth.iter().any(|value| !value.is_finite() || *value < 0.0) {
            return Err(KeystoneError::invalid("DoF depth must be finite, non-negative and sized"));
        }
        let s = &self.settings;
        self.depth = depth.to_vec();
        for (coc, distance) in self.coc.iter_mut().zip(depth) {
            let blur = s.aperture * (*distance as f64 - s.focus_distance).abs()
                / (*distance as f64).max(0.01) * s.focal_length;
            *coc = blur.clamp(0.0, 1.0) as f32;
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "depth": self.depth, "coc": self.coc, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = DofSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("DoF settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        let restore = |key: &str, target: &mut Vec<f32>| -> Result<()> {
            if let Some(values) = value.get(key).and_then(Value::as_array) {
                if values.len() != target.len() {
                    return Err(KeystoneError::invalid("DoF field array has wrong size"));
                }
                for (index, entry) in values.iter().enumerate() {
                    target[index] = entry.as_f64()
                        .ok_or_else(|| KeystoneError::invalid("DoF field must be numeric"))? as f32;
                }
            }
            Ok(())
        };
        restore("depth", &mut runtime.depth)?;
        restore("coc", &mut runtime.coc)?;
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "focus_distance": self.settings.focus_distance,
            "texels": self.coc.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_depth() {
        let mut runtime = DofRuntime::new(DofSettings::new(4, 4, 1.0, 0.1, 1.0).unwrap()).unwrap();
        assert!(runtime.step(&[0.0]).is_err());
    }

    #[test]
    fn settings_reject_invalid_focus() {
        assert!(DofSettings::new(4, 4, 0.0, 0.1, 1.0).is_err());
    }
}
