//! Deterministic screen-space global illumination settings and indirect field.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable screen-space GI configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct GiSettings {
    pub width: usize,
    pub height: usize,
    pub radius: f64,
    pub samples: usize,
    pub intensity: f64,
}

impl GiSettings {
    pub fn new(width: usize, height: usize, radius: f64, samples: usize, intensity: f64) -> Result<Self> {
        if width == 0 || height == 0
            || !radius.is_finite() || radius <= 0.0
            || !(4..=32).contains(&samples)
            || !intensity.is_finite() || intensity < 0.0 {
            return Err(KeystoneError::invalid("screen-space GI settings are invalid"));
        }
        Ok(Self { width, height, radius, samples, intensity })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "radius": self.radius,
            "samples": self.samples, "intensity": self.intensity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("radius").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "radius": self.radius})
    }
}

/// Fixed-step screen-space GI state with a replayable indirect field.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenSpaceGiRuntime {
    settings: GiSettings,
    indirect: Vec<f32>,
    time: f64,
    tick: u64,
}

impl ScreenSpaceGiRuntime {
    pub fn new(settings: GiSettings) -> Result<Self> {
        let texels = settings.width * settings.height * 3;
        Ok(Self { settings, indirect: vec![0.0; texels], time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &GiSettings { &self.settings }
    pub fn indirect(&self) -> &[f32] { &self.indirect }
    pub fn time(&self) -> f64 { self.time }

    /// Rebuild the three-channel indirect field for an absolute sample time.
    pub fn step(&mut self, time: f64) -> Result<Value> {
        if !time.is_finite() {
            return Err(KeystoneError::invalid("screen-space GI time must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                for (channel, phase) in [0.0f64, 1.1, 2.2].into_iter().enumerate() {
                    let mut sum = 0.0f64;
                    for i in 0..s.samples {
                        let angle = i as f64 * 2.399963 + phase;
                        let albedo = 0.5
                            + 0.25 * (x as f64 * 0.1 + angle).sin()
                            * (y as f64 * 0.1 + angle).cos();
                        let sky = 0.5 + 0.5 * (i as f64 * 0.7 + phase + time).cos();
                        let falloff = 1.0 / (1.0 + s.radius * i as f64);
                        sum += albedo * sky * falloff;
                    }
                    let value = (sum / s.samples as f64 * s.intensity).clamp(0.0, 1.0);
                    self.indirect[(y * s.width + x) * 3 + channel] = value as f32;
                }
            }
        }
        self.time = time;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "indirect": self.indirect, "time": self.time, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = GiSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("GI settings required"))?)?;
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        let mut runtime = Self::new(settings)?;
        runtime.step(time)?;
        if let Some(indirect) = value.get("indirect").and_then(Value::as_array) {
            if indirect.len() != runtime.indirect.len() {
                return Err(KeystoneError::invalid("GI indirect field has the wrong size"));
            }
            for (index, entry) in indirect.iter().enumerate() {
                runtime.indirect[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("GI indirect value must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"tick": self.tick, "time": self.time, "radius": self.settings.radius,
            "samples": self.settings.samples, "texels": self.settings.width * self.settings.height})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_samples() {
        assert!(GiSettings::new(4, 4, 0.5, 2, 0.8).is_err());
        assert!(GiSettings::new(4, 4, 0.5, 33, 0.8).is_err());
        assert!(GiSettings::new(4, 4, 0.5, 4, 0.8).is_ok());
    }

    #[test]
    fn runtime_rejects_bad_time() {
        let mut runtime = ScreenSpaceGiRuntime::new(
            GiSettings::new(4, 4, 0.5, 8, 0.8).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
        assert!(runtime.step(f64::INFINITY).is_err());
    }
}
