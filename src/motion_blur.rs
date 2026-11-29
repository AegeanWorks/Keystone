//! Deterministic camera motion blur with replayable velocity state.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Serializable motion-blur settings.
#[derive(Debug, Clone, PartialEq)]
pub struct BlurSettings {
    pub width: usize,
    pub height: usize,
    pub shutter: f64,
    pub intensity: f64,
}

impl BlurSettings {
    pub fn new(width: usize, height: usize, shutter: f64, intensity: f64) -> Result<Self> {
        if width == 0 || height == 0 || !shutter.is_finite() || !(0.0..=1.0).contains(&shutter)
            || !intensity.is_finite() || intensity < 0.0 {
            return Err(KeystoneError::invalid("motion-blur settings are invalid"));
        }
        Ok(Self { width, height, shutter, intensity })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "shutter": self.shutter,
            "intensity": self.intensity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("shutter").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("intensity").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "shutter": self.shutter})
    }
}

/// Fixed-step motion-blur velocity field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct BlurRuntime {
    settings: BlurSettings,
    velocity: Vec<(f32, f32)>,
    tick: u64,
}

impl BlurRuntime {
    pub fn new(settings: BlurSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, velocity: vec![(0.0, 0.0); texels], tick: 0 })
    }

    pub fn settings(&self) -> &BlurSettings { &self.settings }
    pub fn velocity(&self) -> &[(f32, f32)] { &self.velocity }

    pub fn step(&mut self, camera: Vec3) -> Result<Value> {
        camera.require_finite("blur camera")?;
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let drift_x = (y as f64 * 0.1).sin() * 0.05;
                let drift_y = (x as f64 * 0.1).cos() * 0.05;
                self.velocity[y * s.width + x] = (
                    (camera.x * s.intensity + drift_x) as f32,
                    (camera.y * s.intensity + drift_y) as f32,
                );
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "velocity": self.velocity.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
            "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = BlurSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("blur settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(velocity) = value.get("velocity").and_then(Value::as_array) {
            if velocity.len() != runtime.velocity.len() {
                return Err(KeystoneError::invalid("blur velocity array has wrong size"));
            }
            for (index, entry) in velocity.iter().enumerate() {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("blur velocity must be a pair"))?;
                if pair.len() != 2 { return Err(KeystoneError::invalid("blur velocity needs two axes")); }
                runtime.velocity[index] = (
                    pair[0].as_f64().unwrap_or(0.0) as f32,
                    pair[1].as_f64().unwrap_or(0.0) as f32,
                );
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "shutter": self.settings.shutter,
            "texels": self.velocity.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_nonfinite_camera() {
        let mut runtime = BlurRuntime::new(BlurSettings::new(4, 4, 0.5, 1.0).unwrap()).unwrap();
        assert!(runtime.step(Vec3::new(f64::NAN, 0.0, 0.0)).is_err());
    }

    #[test]
    fn settings_reject_invalid_shutter() {
        assert!(BlurSettings::new(4, 4, 1.5, 1.0).is_err());
    }
}
