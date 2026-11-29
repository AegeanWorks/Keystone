//! Deterministic subsurface scattering with replayable diffusion state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable subsurface-scattering settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SssSettings {
    width: usize,
    height: usize,
    radius: f64,
    samples: usize,
    tint: [f64; 3],
    strength: f64,
}

impl SssSettings {
    pub fn new(
        width: usize, height: usize, radius: f64, samples: usize,
        tint: [f64; 3], strength: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !radius.is_finite() || radius <= 0.0
            || !(4..=24).contains(&samples)
            || !tint.iter().all(|channel| channel.is_finite() && *channel >= 0.0)
            || !strength.is_finite() || strength < 0.0 {
            return Err(KeystoneError::invalid("subsurface scattering settings are invalid"));
        }
        Ok(Self { width, height, radius, samples, tint, strength })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "radius": self.radius,
            "samples": self.samples, "tint": self.tint, "strength": self.strength})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tint = value.get("tint").and_then(Value::as_array);
        let channel = |index: usize| -> f64 {
            tint.and_then(|channels| channels.get(index)).and_then(Value::as_f64).unwrap_or(f64::NAN)
        };
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("radius").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
            [channel(0), channel(1), channel(2)],
            value.get("strength").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn tint(&self) -> [f64; 3] { self.tint }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "radius": self.radius})
    }
}

/// Fixed-step subsurface diffusion field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct SubsurfaceRuntime {
    settings: SssSettings,
    diffusion: Vec<f32>,
    time: f64,
    tick: u64,
}

impl SubsurfaceRuntime {
    pub fn new(settings: SssSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, diffusion: vec![0.0; texels], time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &SssSettings { &self.settings }
    pub fn diffusion(&self) -> &[f32] { &self.diffusion }
    pub fn time(&self) -> f64 { self.time }

    pub fn step(&mut self, time: f64) -> Result<Value> {
        if !time.is_finite() {
            return Err(KeystoneError::invalid("subsurface scattering time must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let thickness = 0.5 + 0.5 * (x as f64 * 0.12 + time).sin()
                    * (y as f64 * 0.1 - time).cos();
                let mut scatter = 0.0f64;
                for i in 0..s.samples {
                    scatter += (-(i as f64) * s.radius / s.samples as f64).exp()
                        * (i as f64 * 0.8 + time).cos() / s.samples as f64;
                }
                self.diffusion[y * s.width + x] =
                    (thickness * scatter * s.strength).clamp(0.0, 1.0) as f32;
            }
        }
        self.time = time;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "diffusion": self.diffusion, "time": self.time, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = SssSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("SSS settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        runtime.step(time)?;
        if let Some(diffusion) = value.get("diffusion").and_then(Value::as_array) {
            if diffusion.len() != runtime.diffusion.len() {
                return Err(KeystoneError::invalid("SSS diffusion has the wrong size"));
            }
            for (index, entry) in diffusion.iter().enumerate() {
                runtime.diffusion[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("SSS diffusion must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "time": self.time,
            "radius": self.settings.radius, "samples": self.settings.samples,
            "texels": self.diffusion.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_samples() {
        assert!(SssSettings::new(4, 4, 0.5, 2, [1.0, 0.4, 0.25], 0.9).is_err());
        assert!(SssSettings::new(4, 4, 0.5, 25, [1.0, 0.4, 0.25], 0.9).is_err());
        assert!(SssSettings::new(4, 4, 0.5, 4, [1.0, 0.4, 0.25], 0.9).is_ok());
    }

    #[test]
    fn runtime_rejects_bad_time() {
        let mut runtime = SubsurfaceRuntime::new(
            SssSettings::new(4, 4, 0.5, 8, [1.0, 0.4, 0.25], 0.9).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
        assert!(runtime.step(f64::INFINITY).is_err());
    }
}
