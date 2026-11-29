//! Deterministic screen-space contact shadow settings and occlusion.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable contact shadow configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct ContactShadowSettings {
    pub width: usize,
    pub height: usize,
    pub samples: usize,
    pub radius: f64,
    pub intensity: f64,
    pub bias: f64,
}

impl ContactShadowSettings {
    pub fn new(
        width: usize, height: usize, samples: usize, radius: f64, intensity: f64, bias: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || samples == 0 || samples > 32
            || !radius.is_finite() || radius <= 0.0
            || !intensity.is_finite() || intensity < 0.0
            || !bias.is_finite() || bias < 0.0 {
            return Err(KeystoneError::invalid("contact shadow settings are invalid"));
        }
        Ok(Self { width, height, samples, radius, intensity, bias })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "samples": self.samples,
            "radius": self.radius, "intensity": self.intensity, "bias": self.bias})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("radius").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("bias").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "samples": self.samples,
            "intensity": self.intensity})
    }
}

/// Fixed-step contact shadow occlusion state.
#[derive(Debug, Clone, PartialEq)]
pub struct ContactShadowRuntime {
    settings: ContactShadowSettings,
    occlusion: Vec<f32>,
    time: f64,
    tick: u64,
}

impl ContactShadowRuntime {
    pub fn new(settings: ContactShadowSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, occlusion: vec![0.0; texels], time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &ContactShadowSettings { &self.settings }
    pub fn occlusion(&self) -> &[f32] { &self.occlusion }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("contact shadow step must be positive and finite"));
        }
        self.time += dt;
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64;
                let v = y as f64 / s.height as f64;
                let mut shadow = 0.0f64;
                for sample in 0..s.samples {
                    let angle = sample as f64 * 2.399963 + self.time;
                    let reach = s.radius * (sample as f64 + 1.0) / s.samples as f64;
                    let su = u + angle.cos() * reach;
                    let sv = v + angle.sin() * reach;
                    let occluder = (0.5 + 0.5 * (su * 9.0).sin() * (sv * 7.0).cos()).max(0.0);
                    shadow += occluder * (1.0 - (sample as f64 / s.samples as f64));
                }
                let normalized = shadow / s.samples as f64;
                self.occlusion[y * s.width + x] =
                    ((normalized - s.bias).max(0.0) * s.intensity).min(1.0) as f32;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "occlusion": self.occlusion, "time": self.time, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ContactShadowSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("shadow settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(occlusion) = value.get("occlusion").and_then(Value::as_array) {
            if occlusion.len() != runtime.occlusion.len() {
                return Err(KeystoneError::invalid("shadow occlusion has the wrong size"));
            }
            for (index, entry) in occlusion.iter().enumerate() {
                runtime.occlusion[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("shadow occlusion must be numeric"))? as f32;
            }
        }
        runtime.time = value.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "time": self.time,
            "samples": self.settings.samples, "texels": self.occlusion.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = ContactShadowRuntime::new(ContactShadowSettings::new(
            4, 4, 4, 0.5, 0.8, 0.01).unwrap()).unwrap();
        assert!(runtime.step(0.0).is_err());
    }

    #[test]
    fn settings_reject_excess_samples() {
        assert!(ContactShadowSettings::new(4, 4, 64, 0.5, 0.8, 0.01).is_err());
    }
}
