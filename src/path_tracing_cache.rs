//! Deterministic CPU path-tracing radiance cache with replayable jitter samples.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable path-tracing cache settings.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceSettings {
    pub width: usize,
    pub height: usize,
    pub samples: usize,
    pub seed: u64,
    pub max_bounces: usize,
}

impl TraceSettings {
    pub fn new(
        width: usize, height: usize, samples: usize, seed: u64, max_bounces: usize,
    ) -> Result<Self> {
        if width == 0 || height == 0
            || !(1..=64).contains(&samples)
            || !(1..=8).contains(&max_bounces) {
            return Err(KeystoneError::invalid("path-tracing settings are invalid"));
        }
        Ok(Self { width, height, samples, seed, max_bounces })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "samples": self.samples,
            "seed": self.seed, "max_bounces": self.max_bounces})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
            value.get("max_bounces").and_then(Value::as_u64).unwrap_or(0) as usize,
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "samples": self.samples})
    }
}

/// Fixed-step CPU radiance cache driven by an LCG jitter stream.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceRuntime {
    settings: TraceSettings,
    state: u64,
    radiance: Vec<f32>,
    tick: u64,
}

impl TraceRuntime {
    pub fn new(settings: TraceSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        let seed = settings.seed;
        Ok(Self { settings, state: seed, radiance: vec![0.0; texels], tick: 0 })
    }

    pub fn settings(&self) -> &TraceSettings { &self.settings }
    pub fn radiance(&self) -> &[f32] { &self.radiance }

    /// Advance the deterministic LCG and return the new state.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.state
    }

    /// Rebuild the cache for one tick using jittered scene-proxy samples.
    pub fn step(&mut self) -> Result<Value> {
        let width = self.settings.width;
        let height = self.settings.height;
        let samples = self.settings.samples;
        let bounces = self.settings.max_bounces;
        for y in 0..height {
            for x in 0..width {
                let mut total = 0.0f64;
                for _ in 0..samples {
                    let u = (x as f64 + (self.next() % 1000) as f64 / 1000.0) / width as f64;
                    let v = (y as f64 + (self.next() % 1000) as f64 / 1000.0) / height as f64;
                    let proxy = 0.3 + 0.5 * (u * 6.2831853).sin() * (v * 6.2831853).cos();
                    for bounce in 0..bounces {
                        total += proxy / (bounce + 1) as f64;
                    }
                }
                let value = (total / samples as f64).clamp(0.0, 1.0);
                self.radiance[y * width + x] = value as f32;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(), "state": self.state,
            "radiance": self.radiance, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = TraceSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("path-tracing settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(values) = value.get("radiance").and_then(Value::as_array) {
            if values.len() != runtime.radiance.len() {
                return Err(KeystoneError::invalid("path-tracing radiance has wrong size"));
            }
            for (index, entry) in values.iter().enumerate() {
                runtime.radiance[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("path-tracing radiance must be numeric"))? as f32;
            }
        }
        runtime.state = value.get("state").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("path-tracing state required"))?;
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("path-tracing tick required"))?;
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        let mean = if self.radiance.is_empty() {
            0.0
        } else {
            self.radiance.iter().map(|value| *value as f64).sum::<f64>()
                / self.radiance.len() as f64
        };
        json!({"schema": 1, "tick": self.tick, "samples": self.settings.samples,
            "texels": self.radiance.len(), "mean_radiance": mean})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_samples() {
        assert!(TraceSettings::new(32, 24, 0, 0xC0FFEE, 3).is_err());
        assert!(TraceSettings::new(32, 24, 4, 0xC0FFEE, 3).is_ok());
    }

    #[test]
    fn lcg_deterministic() {
        let settings = TraceSettings::new(2, 2, 1, 7, 1).unwrap();
        let mut first = TraceRuntime::new(settings.clone()).unwrap();
        let mut replay = TraceRuntime::new(settings).unwrap();
        for _ in 0..8 {
            assert_eq!(first.next(), replay.next());
        }
        let mut other = TraceRuntime::new(
            TraceSettings::new(2, 2, 1, 8, 1).unwrap()).unwrap();
        assert_ne!(first.next(), other.next());
    }
}
