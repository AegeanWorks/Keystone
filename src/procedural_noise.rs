//! Deterministic procedural noise with replayable CPU-only field state.
//!
//! All arithmetic is scalar f64 in fixed order, so two runtimes with the same
//! settings produce bit-identical fields and reports on every tick.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Interpolation style used by the noise field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseKind {
    Value,
    Gradient,
}

/// One noise probe in field coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct NoiseSample {
    pub x: f64,
    pub y: f64,
    pub value: f64,
}

impl NoiseSample {
    pub fn to_json(&self) -> Value {
        json!({"x": self.x, "y": self.y, "value": self.value})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            x: value.get("x").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("noise sample needs x"))?,
            y: value.get("y").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("noise sample needs y"))?,
            value: value.get("value").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("noise sample needs value"))?,
        })
    }
}

/// Serializable noise-field settings.
#[derive(Debug, Clone, PartialEq)]
pub struct NoiseSettings {
    pub width: usize,
    pub height: usize,
    pub frequency: f64,
    pub seed: u64,
    pub octaves: usize,
    pub kind: NoiseKind,
}

impl NoiseSettings {
    pub fn new(
        width: usize,
        height: usize,
        frequency: f64,
        seed: u64,
        octaves: usize,
        kind: NoiseKind,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !frequency.is_finite() || frequency <= 0.0
            || frequency > 1e6 || !(1..=8).contains(&octaves) {
            return Err(KeystoneError::invalid("noise settings are invalid"));
        }
        Ok(Self { width, height, frequency, seed, octaves, kind })
    }

    pub fn to_json(&self) -> Value {
        let kind = match self.kind {
            NoiseKind::Value => "value",
            NoiseKind::Gradient => "gradient",
        };
        json!({
            "width": self.width,
            "height": self.height,
            "frequency": self.frequency,
            "seed": self.seed,
            "octaves": self.octaves,
            "kind": kind,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let kind = match value.get("kind").and_then(Value::as_str) {
            Some(name) if name.eq_ignore_ascii_case("gradient") => NoiseKind::Gradient,
            _ => NoiseKind::Value,
        };
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("frequency").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
            value.get("octaves").and_then(Value::as_u64).unwrap_or(0) as usize,
            kind,
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "octaves": self.octaves})
    }
}

/// Fixed-step procedural noise field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct NoiseRuntime {
    settings: NoiseSettings,
    field: Vec<f32>,
    tick: u64,
}

impl NoiseRuntime {
    pub fn new(settings: NoiseSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        let mut runtime = Self { settings, field: vec![0.0; texels], tick: 0 };
        runtime.rebuild()?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &NoiseSettings { &self.settings }
    pub fn field(&self) -> &[f32] { &self.field }
    pub fn tick(&self) -> u64 { self.tick }

    /// Stable lattice hash in -1..1. The constants are mixed with wrapping
    /// arithmetic so identical coordinates always map to the same value.
    fn lattice(&self, ix: i64, iy: i64, octave: usize) -> f64 {
        let mixed = self.settings.seed
            ^ (ix.wrapping_mul(374761393) as u64)
            ^ (iy.wrapping_mul(668265263) as u64)
            ^ (octave as u64).wrapping_mul(1442695041);
        let mut state = mixed.wrapping_mul(6364136223846793005);
        state ^= state >> 33;
        state = state.wrapping_mul(0x9E3779B97F4A7C15);
        state ^= state >> 29;
        ((state as i64) as f64 / i64::MAX as f64).clamp(-1.0, 1.0)
    }

    fn smooth(t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Sample the fractal field at normalized coordinates.
    pub fn sample(&self, x: f64, y: f64) -> Result<f64> {
        if !x.is_finite() || !y.is_finite() {
            return Err(KeystoneError::invalid("noise coordinates must be finite"));
        }
        let mut total = 0.0;
        let mut norm = 0.0;
        for octave in 0..self.settings.octaves {
            let frequency = self.settings.frequency * (1u64 << octave) as f64;
            let amplitude = 0.5_f64.powi(octave as i32);
            let fx = (x * frequency).clamp(-1e12, 1e12);
            let fy = (y * frequency).clamp(-1e12, 1e12);
            let ix = fx.floor() as i64;
            let iy = fy.floor() as i64;
            let tx = Self::smooth(fx - ix as f64);
            let ty = Self::smooth(fy - iy as f64);

            let corner = |ox: i64, oy: i64| -> f64 {
                let value = self.lattice(ix + ox, iy + oy, octave);
                if self.settings.kind == NoiseKind::Value {
                    value
                } else {
                    let angle = value * std::f64::consts::PI;
                    angle.cos() * (fx - (ix + ox) as f64)
                        + angle.sin() * (fy - (iy + oy) as f64)
                }
            };
            let bottom = corner(0, 0) * (1.0 - tx) + corner(1, 0) * tx;
            let top = corner(0, 1) * (1.0 - tx) + corner(1, 1) * tx;
            total += (bottom * (1.0 - ty) + top * ty) * amplitude;
            norm += amplitude;
        }
        Ok((total / norm).clamp(-1.0, 1.0))
    }

    /// Sample one probe with its coordinates retained.
    pub fn sample_point(&self, x: f64, y: f64) -> Result<NoiseSample> {
        Ok(NoiseSample { x, y, value: self.sample(x, y)? })
    }

    fn rebuild(&mut self) -> Result<()> {
        let width = self.settings.width;
        let height = self.settings.height;
        for y in 0..height {
            for x in 0..width {
                let u = x as f64 / width as f64;
                let v = y as f64 / height as f64;
                let value = self.sample(u, v)? as f32;
                self.field[y * width + x] = value;
            }
        }
        Ok(())
    }

    /// Rebuild every texel and advance the replay tick by one.
    pub fn step(&mut self) -> Result<Value> {
        self.rebuild()?;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "field": self.field,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        if value.get("schema").and_then(Value::as_u64).unwrap_or(1) != 1 {
            return Err(KeystoneError::invalid("unsupported noise schema"));
        }
        let settings = NoiseSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("noise settings required"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        if let Some(field) = value.get("field").and_then(Value::as_array) {
            if field.len() != runtime.field.len() {
                return Err(KeystoneError::invalid("noise field has wrong size"));
            }
            for (index, entry) in field.iter().enumerate() {
                let number = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("noise field must be numeric"))?;
                if !number.is_finite() {
                    return Err(KeystoneError::invalid("noise field must be finite"));
                }
                runtime.field[index] = number as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for &value in &self.field {
            let value = value as f64;
            min = min.min(value);
            max = max.max(value);
        }
        json!({
            "schema": 1,
            "tick": self.tick,
            "texels": self.field.len(),
            "min": min,
            "max": max,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_octaves() {
        assert!(NoiseSettings::new(4, 4, 1.0, 7, 0, NoiseKind::Value).is_err());
        assert!(NoiseSettings::new(4, 4, 1.0, 7, 9, NoiseKind::Value).is_err());
        assert!(NoiseSettings::new(4, 4, 1.0, 7, 4, NoiseKind::Value).is_ok());
    }

    #[test]
    fn sample_is_deterministic() {
        let settings = || NoiseSettings::new(8, 8, 2.0, 17, 4, NoiseKind::Value).unwrap();
        let first = NoiseRuntime::new(settings()).unwrap();
        let second = NoiseRuntime::new(settings()).unwrap();
        let value = first.sample(0.25, 0.75).unwrap();
        assert_eq!(value, second.sample(0.25, 0.75).unwrap());
        assert!(value >= -1.0 && value <= 1.0);
        assert!(first.sample(f64::NAN, 0.0).is_err());
    }
}
