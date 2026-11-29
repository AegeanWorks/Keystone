//! Deterministic volumetric fog settings and density integration.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Serializable volumetric fog parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct FogSettings {
    pub width: usize,
    pub height: usize,
    pub density: f64,
    pub anisotropy: f64,
    pub height_falloff: f64,
    pub steps: usize,
    pub ambient: Vec3,
}

impl FogSettings {
    pub fn new(
        width: usize, height: usize, density: f64, anisotropy: f64,
        height_falloff: f64, steps: usize, ambient: Vec3,
    ) -> Result<Self> {
        if width == 0 || height == 0 || steps == 0 || steps > 64
            || !density.is_finite() || density < 0.0
            || !anisotropy.is_finite() || !(-1.0..=1.0).contains(&anisotropy)
            || !height_falloff.is_finite() || height_falloff < 0.0 {
            return Err(KeystoneError::invalid("fog settings are invalid"));
        }
        ambient.require_finite("fog ambient")?;
        Ok(Self { width, height, density, anisotropy, height_falloff, steps, ambient })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "density": self.density,
            "anisotropy": self.anisotropy, "height_falloff": self.height_falloff,
            "steps": self.steps, "ambient": self.ambient.as_array()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let ambient = value.get("ambient").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("fog ambient is required"))?;
        if ambient.len() != 3 { return Err(KeystoneError::invalid("fog ambient needs three channels")); }
        let number = |index: usize| ambient[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("fog ambient must be numeric"));
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("density").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("anisotropy").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("height_falloff").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("steps").and_then(Value::as_u64).unwrap_or(0) as usize,
            Vec3::new(number(0)?, number(1)?, number(2)?),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "density": self.density,
            "steps": self.steps, "anisotropy": self.anisotropy})
    }
}

/// Fixed-step fog state with a replayable integrated density field.
#[derive(Debug, Clone, PartialEq)]
pub struct FogRuntime {
    settings: FogSettings,
    integral: Vec<f32>,
    time: f64,
    tick: u64,
}

impl FogRuntime {
    pub fn new(settings: FogSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, integral: vec![0.0; texels], time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &FogSettings { &self.settings }
    pub fn integral(&self) -> &[f32] { &self.integral }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("fog step must be positive and finite"));
        }
        self.time += dt;
        let settings = &self.settings;
        let step_size = 1.0 / settings.steps as f64;
        for y in 0..settings.height {
            for x in 0..settings.width {
                let mut accumulated = 0.0f64;
                for step in 0..settings.steps {
                    let depth = step as f64 * step_size;
                    let wave = 0.5 + 0.5 * (x as f64 * 0.1 + self.time * 0.5 + depth * 2.0).sin()
                        * (y as f64 * 0.1 - self.time * 0.3).cos();
                    let local = settings.density * wave
                        * (-settings.height_falloff * depth).exp();
                    accumulated += local * step_size;
                }
                self.integral[y * settings.width + x] = (accumulated.max(0.0).min(1.0)) as f32;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "integral": self.integral, "time": self.time, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = FogSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("fog settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(integral) = value.get("integral").and_then(Value::as_array) {
            if integral.len() != runtime.integral.len() {
                return Err(KeystoneError::invalid("fog integral has the wrong size"));
            }
            for (index, entry) in integral.iter().enumerate() {
                runtime.integral[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("fog integral must be numeric"))? as f32;
            }
        }
        runtime.time = value.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "time": self.time,
            "width": self.settings.width, "height": self.settings.height,
            "steps": self.settings.steps, "density": self.settings.density,
            "texels": self.integral.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = FogRuntime::new(FogSettings::new(
            4, 4, 0.5, 0.0, 0.1, 4, Vec3::ONE).unwrap()).unwrap();
        assert!(runtime.step(0.0).is_err());
    }

    #[test]
    fn settings_reject_out_of_range() {
        assert!(FogSettings::new(4, 4, 0.5, 2.0, 0.1, 4, Vec3::ONE).is_err());
    }
}
