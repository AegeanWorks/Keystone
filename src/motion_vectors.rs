//! Deterministic screen-space motion vector field.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Serializable motion vector generation settings.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionVectorSettings {
    pub width: usize,
    pub height: usize,
    pub depth_scale: f64,
    pub velocity_scale: f64,
}

impl MotionVectorSettings {
    pub fn new(
        width: usize, height: usize, depth_scale: f64, velocity_scale: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !depth_scale.is_finite()
            || !velocity_scale.is_finite() || velocity_scale < 0.0 {
            return Err(KeystoneError::invalid("motion vector settings are invalid"));
        }
        Ok(Self { width, height, depth_scale, velocity_scale })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "depth_scale": self.depth_scale, "velocity_scale": self.velocity_scale})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("depth_scale").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("velocity_scale").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height})
    }
}

/// Fixed-step motion vector field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionFieldRuntime {
    settings: MotionVectorSettings,
    vectors: Vec<(f32, f32)>,
    camera: Vec3,
    tick: u64,
}

impl MotionFieldRuntime {
    pub fn new(settings: MotionVectorSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, vectors: vec![(0.0, 0.0); texels], camera: Vec3::ZERO, tick: 0 })
    }

    pub fn settings(&self) -> &MotionVectorSettings { &self.settings }
    pub fn vectors(&self) -> &[(f32, f32)] { &self.vectors }
    pub fn camera(&self) -> Vec3 { self.camera }

    pub fn step(&mut self, camera: Vec3) -> Result<Value> {
        camera.require_finite("motion camera")?;
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64;
                let parallax = (u * 6.2831853 + camera.z * 0.2).sin() * s.depth_scale;
                self.vectors[y * s.width + x] = (
                    (camera.x * s.velocity_scale + parallax) as f32,
                    (camera.y * s.velocity_scale + parallax * 0.5) as f32,
                );
            }
        }
        self.camera = camera;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "settings": self.settings.to_json(),
            "vectors": self.vectors.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
            "camera": self.camera.as_array(), "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = MotionVectorSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("motion settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(vectors) = value.get("vectors").and_then(Value::as_array) {
            if vectors.len() != runtime.vectors.len() {
                return Err(KeystoneError::invalid("motion vector array has wrong size"));
            }
            for (index, entry) in vectors.iter().enumerate() {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("motion vector must be a pair"))?;
                if pair.len() != 2 { return Err(KeystoneError::invalid("motion vector needs two axes")); }
                runtime.vectors[index] = (
                    pair[0].as_f64().unwrap_or(0.0) as f32,
                    pair[1].as_f64().unwrap_or(0.0) as f32,
                );
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "width": self.settings.width,
            "height": self.settings.height, "texels": self.vectors.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_nonfinite_camera() {
        let mut runtime = MotionFieldRuntime::new(
            MotionVectorSettings::new(4, 4, 0.5, 1.0).unwrap()).unwrap();
        assert!(runtime.step(Vec3::new(f64::NAN, 0.0, 0.0)).is_err());
    }

    #[test]
    fn settings_reject_zero_dimensions() {
        assert!(MotionVectorSettings::new(0, 4, 0.5, 1.0).is_err());
    }
}
