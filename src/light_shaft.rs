//! Deterministic screen-space light shafts with replayable state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable light-shaft settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaftSettings {
    pub width: usize,
    pub height: usize,
    pub density: f64,
    pub decay: f64,
}

impl ShaftSettings {
    pub fn new(width: usize, height: usize, density: f64, decay: f64) -> Result<Self> {
        if width == 0 || height == 0 || !density.is_finite() || density < 0.0
            || !decay.is_finite() || !(0.0..=1.0).contains(&decay) {
            return Err(KeystoneError::invalid("light-shaft settings are invalid"));
        }
        Ok(Self { width, height, density, decay })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "density": self.density, "decay": self.decay})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("density").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("decay").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "density": self.density})
    }
}

/// Fixed-step radial shaft accumulation with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaftRuntime {
    settings: ShaftSettings,
    sun: (f64, f64),
    shafts: Vec<f32>,
    tick: u64,
}

impl ShaftRuntime {
    pub fn new(settings: ShaftSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        let mut runtime = Self {
            settings, sun: (0.5, 0.5), shafts: vec![0.0; texels], tick: 0,
        };
        runtime.step(0.5, 0.5)?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &ShaftSettings { &self.settings }
    pub fn shafts(&self) -> &[f32] { &self.shafts }
    pub fn sun(&self) -> (f64, f64) { self.sun }

    fn occlusion(u: f64, v: f64) -> f64 {
        0.5 + 0.5 * (u * 9.0).sin() * (v * 7.0).cos()
    }

    pub fn step(&mut self, sun_x: f64, sun_y: f64) -> Result<Value> {
        if !sun_x.is_finite() || !sun_y.is_finite() {
            return Err(KeystoneError::invalid("shaft sun position must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64;
                let v = y as f64 / s.height as f64;
                let dx = (sun_x - u) / 8.0;
                let dy = (sun_y - v) / 8.0;
                let mut total = 0.0;
                let mut weight = 1.0;
                for step in 0..8 {
                    let sample_u = (u + dx * step as f64).clamp(0.0, 1.0);
                    let sample_v = (v + dy * step as f64).clamp(0.0, 1.0);
                    total += Self::occlusion(sample_u, sample_v) * weight;
                    weight *= s.decay;
                }
                self.shafts[y * s.width + x] =
                    (total / 8.0 * s.density).clamp(0.0, 1.0) as f32;
            }
        }
        self.sun = (sun_x, sun_y);
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "sun": [self.sun.0, self.sun.1], "shafts": self.shafts, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ShaftSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("shaft settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        let sun = value.get("sun").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("shaft sun required"))?;
        if sun.len() != 2 { return Err(KeystoneError::invalid("shaft sun needs two axes")); }
        let x = sun[0].as_f64().ok_or_else(|| KeystoneError::invalid("shaft sun must be numeric"))?;
        let y = sun[1].as_f64().ok_or_else(|| KeystoneError::invalid("shaft sun must be numeric"))?;
        runtime.step(x, y)?;
        if let Some(shafts) = value.get("shafts").and_then(Value::as_array) {
            if shafts.len() != runtime.shafts.len() {
                return Err(KeystoneError::invalid("shaft array has wrong size"));
            }
            for (index, entry) in shafts.iter().enumerate() {
                runtime.shafts[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("shaft value must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "density": self.settings.density,
            "decay": self.settings.decay, "texels": self.shafts.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_sun() {
        let mut runtime = ShaftRuntime::new(
            ShaftSettings::new(4, 4, 0.9, 0.96).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN, 0.5).is_err());
    }

    #[test]
    fn settings_reject_bad_decay() {
        assert!(ShaftSettings::new(4, 4, 0.9, 1.5).is_err());
    }
}
