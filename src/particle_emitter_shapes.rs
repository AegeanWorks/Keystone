//! Deterministic, CPU-only particle emitter shape sampler with replayable state.
//!
//! No GPU device is involved: every sample comes from a fixed LCG stream, so a
//! snapshot round-trip resumes the exact same sequence on any platform.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const LCG_INCREMENT: u64 = 1_442_695_040_888_963_407;
const INV_2_53: f64 = 1.0 / 9_007_199_254_740_992.0;

/// Supported emitter volume shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmitterShape {
    Point,
    Circle,
    Box,
    Ring,
    Sphere,
}

impl EmitterShape {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Circle => "circle",
            Self::Box => "box",
            Self::Ring => "ring",
            Self::Sphere => "sphere",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "point" => Ok(Self::Point),
            "circle" => Ok(Self::Circle),
            "box" => Ok(Self::Box),
            "ring" => Ok(Self::Ring),
            "sphere" => Ok(Self::Sphere),
            other => Err(KeystoneError::invalid(format!("unknown emitter shape: {other}"))),
        }
    }
}

/// Serializable emitter configuration. All dimensions must be positive and finite.
#[derive(Debug, Clone, PartialEq)]
pub struct EmitterSettings {
    pub shape: EmitterShape,
    pub seed: u64,
    pub radius: f64,
    pub width: f64,
    pub height: f64,
    pub max_particles: usize,
}

impl EmitterSettings {
    pub fn new(
        shape: EmitterShape,
        seed: u64,
        radius: f64,
        width: f64,
        height: f64,
        max_particles: usize,
    ) -> Result<Self> {
        if !radius.is_finite() || radius <= 0.0
            || !width.is_finite() || width <= 0.0
            || !height.is_finite() || height <= 0.0
            || max_particles == 0 || max_particles > 65536
        {
            return Err(KeystoneError::invalid(
                "emitter needs finite positive dimensions and a positive particle cap",
            ));
        }
        Ok(Self { shape, seed, radius, width, height, max_particles })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "shape": self.shape.as_str(),
            "seed": self.seed,
            "radius": self.radius,
            "width": self.width,
            "height": self.height,
            "max_particles": self.max_particles,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("emitter settings need {key}")))
        };
        let cap = value.get("max_particles").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("emitter settings need max_particles"))?;
        let cap = usize::try_from(cap)
            .map_err(|_| KeystoneError::invalid("emitter max_particles is too large"))?;
        let shape = EmitterShape::from_str(
            value.get("shape").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("emitter settings need shape"))?,
        )?;
        Self::new(
            shape,
            value.get("seed").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("emitter settings need seed"))?,
            number("radius")?,
            number("width")?,
            number("height")?,
            cap,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "shape": self.shape.as_str(),
            "radius": self.radius,
            "max_particles": self.max_particles,
        })
    }
}

/// One immutable particle placement.
#[derive(Debug, Clone, PartialEq)]
pub struct EmitSample {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl EmitSample {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "x": self.x, "y": self.y, "z": self.z})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("emit sample needs {key}")))
        };
        Ok(Self {
            id: value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("emit sample needs id"))?,
            x: number("x")?,
            y: number("y")?,
            z: number("z")?,
        })
    }
}

/// Stateful emitter driven by a single deterministic LCG stream.
pub struct EmitterRuntime {
    settings: EmitterSettings,
    state: u64,
    issued: u64,
    samples: Vec<EmitSample>,
    tick: u64,
}

impl EmitterRuntime {
    pub fn new(settings: EmitterSettings) -> Result<Self> {
        let state = settings.seed;
        Ok(Self { settings, state, issued: 0, samples: Vec::new(), tick: 0 })
    }

    pub fn settings(&self) -> &EmitterSettings { &self.settings }
    pub fn samples(&self) -> &[EmitSample] { &self.samples }
    pub fn issued(&self) -> u64 { self.issued }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        self.state
    }

    /// One LCG draw mapped from the unit interval to minus-one/plus-one.
    fn draw(&mut self) -> f64 {
        (self.next() >> 11) as f64 * INV_2_53 * 2.0 - 1.0
    }

    /// Emit count placements. The retained sample window is capped with FIFO
    /// eviction; the returned batch is always the freshly produced samples.
    pub fn emit(&mut self, count: usize) -> Result<Vec<EmitSample>> {
        if count == 0 {
            return Err(KeystoneError::invalid("emitter count must be positive"));
        }
        if count > self.settings.max_particles {
            return Err(KeystoneError::invalid("emitter batch exceeds the particle cap"));
        }
        let mut produced = Vec::with_capacity(count);
        for _ in 0..count {
            let u = self.draw();
            let v = self.draw();
            let (x, y, z) = match self.settings.shape {
                EmitterShape::Point => (0.0, 0.0, 0.0),
                EmitterShape::Circle => (u * self.settings.radius, v * self.settings.radius, 0.0),
                EmitterShape::Box => (
                    u * self.settings.width * 0.5,
                    v * self.settings.height * 0.5,
                    0.0,
                ),
                EmitterShape::Ring => {
                    let angle = v.atan2(u);
                    (
                        angle.cos() * self.settings.radius,
                        angle.sin() * self.settings.radius,
                        0.0,
                    )
                }
                EmitterShape::Sphere => {
                    let w = self.draw();
                    let length = (u * u + v * v + w * w).sqrt();
                    let (dx, dy, dz) = if length > 1e-12 {
                        (u / length, v / length, w / length)
                    } else {
                        (0.0, 0.0, 1.0)
                    };
                    (
                        dx * self.settings.radius,
                        dy * self.settings.radius,
                        dz * self.settings.radius,
                    )
                }
            };
            let id = self.issued;
            self.issued += 1;
            produced.push(EmitSample { id, x, y, z });
        }
        let overflow = self.samples.len().saturating_add(count)
            .saturating_sub(self.settings.max_particles);
        if overflow > 0 {
            self.samples.drain(..overflow);
        }
        self.samples.extend(produced.iter().cloned());
        Ok(produced)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("emitter step must be positive and finite"));
        }
        self.tick = self.tick.saturating_add(1);
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "state": self.state,
            "issued": self.issued,
            "tick": self.tick,
            "samples": self.samples.iter().map(EmitSample::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("emitter snapshot needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid("unsupported emitter snapshot schema"));
        }
        let settings = EmitterSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("emitter settings required"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        runtime.state = value.get("state").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("emitter snapshot needs state"))?;
        runtime.issued = value.get("issued").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("emitter snapshot needs issued"))?;
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("emitter snapshot needs tick"))?;
        let samples = value.get("samples").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("emitter snapshot needs samples"))?;
        if samples.len() > runtime.settings.max_particles {
            return Err(KeystoneError::invalid("emitter snapshot exceeds sample capacity"));
        }
        runtime.samples = samples.iter().map(EmitSample::from_json).collect::<Result<Vec<_>>>()?;
        if runtime.samples.iter().any(|sample| sample.id >= runtime.issued) {
            return Err(KeystoneError::invalid("emitter snapshot has inconsistent sample ids"));
        }
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "issued": self.issued,
            "cached": self.samples.len(),
            "shape": self.settings.shape.as_str(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_dims() {
        assert!(EmitterSettings::new(EmitterShape::Circle, 7, 0.0, 4.0, 4.0, 8).is_err());
        assert!(EmitterSettings::new(EmitterShape::Circle, 7, f64::NAN, 4.0, 4.0, 8).is_err());
        assert!(EmitterSettings::new(EmitterShape::Circle, 7, 2.0, -4.0, 4.0, 8).is_err());
        assert!(EmitterSettings::new(EmitterShape::Circle, 7, 2.0, 4.0, f64::INFINITY, 8).is_err());
        assert!(EmitterSettings::new(EmitterShape::Circle, 7, 2.0, 4.0, 4.0, 0).is_err());
    }

    #[test]
    fn emit_is_deterministic() {
        let settings = EmitterSettings::new(EmitterShape::Sphere, 7, 2.0, 4.0, 4.0, 64).unwrap();
        let mut first = EmitterRuntime::new(settings.clone()).unwrap();
        let mut replay = EmitterRuntime::new(settings).unwrap();
        assert_eq!(first.emit(5).unwrap(), replay.emit(5).unwrap());
        assert_eq!(first.report(), replay.report());
        assert_eq!(first.to_json(), replay.to_json());
        assert!(first.emit(0).is_err());
    }
}
