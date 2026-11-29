//! Deterministic temporal anti-aliasing settings and history.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable temporal accumulation settings.
#[derive(Debug, Clone, PartialEq)]
pub struct TaaSettings {
    pub width: usize,
    pub height: usize,
    pub blend: f64,
    pub velocity_scale: f64,
    pub clamp_history: bool,
}

impl TaaSettings {
    pub fn new(
        width: usize, height: usize, blend: f64, velocity_scale: f64, clamp_history: bool,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !blend.is_finite() || !(0.0..1.0).contains(&blend)
            || !velocity_scale.is_finite() || velocity_scale < 0.0 {
            return Err(KeystoneError::invalid("TAA settings are invalid"));
        }
        Ok(Self { width, height, blend, velocity_scale, clamp_history })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "blend": self.blend,
            "velocity_scale": self.velocity_scale, "clamp_history": self.clamp_history})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("blend").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("velocity_scale").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("clamp_history").and_then(Value::as_bool).unwrap_or(false),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "blend": self.blend})
    }
}

/// Fixed-step temporal history with replayable accumulation.
#[derive(Debug, Clone, PartialEq)]
pub struct TaaRuntime {
    settings: TaaSettings,
    history: Vec<f32>,
    tick: u64,
}

impl TaaRuntime {
    pub fn new(settings: TaaSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, history: vec![0.0; texels], tick: 0 })
    }

    pub fn settings(&self) -> &TaaSettings { &self.settings }
    pub fn history(&self) -> &[f32] { &self.history }

    pub fn step(&mut self, frame: &[f32]) -> Result<Value> {
        let expected = self.settings.width * self.settings.height;
        if frame.len() != expected || frame.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("TAA frame must be finite and match dimensions"));
        }
        let blend = self.settings.blend;
        for (history, sample) in self.history.iter_mut().zip(frame) {
            let accumulated = *history as f64 * blend + *sample as f64 * (1.0 - blend);
            *history = if self.settings.clamp_history {
                accumulated.clamp(0.0, 1.0) as f32
            } else {
                accumulated as f32
            };
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "history": self.history, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = TaaSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("TAA settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(history) = value.get("history").and_then(Value::as_array) {
            if history.len() != runtime.history.len() {
                return Err(KeystoneError::invalid("TAA history has wrong size"));
            }
            for (index, entry) in history.iter().enumerate() {
                runtime.history[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("TAA history must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "blend": self.settings.blend,
            "texels": self.history.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_wrong_frame_size() {
        let mut runtime = TaaRuntime::new(TaaSettings::new(4, 4, 0.9, 1.0, true).unwrap()).unwrap();
        assert!(runtime.step(&[0.0]).is_err());
    }

    #[test]
    fn settings_reject_invalid_blend() {
        assert!(TaaSettings::new(4, 4, 1.0, 1.0, true).is_err());
    }
}
