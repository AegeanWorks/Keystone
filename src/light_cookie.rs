//! Deterministic light cookie attenuation with replayable settings.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable light-cookie settings.
#[derive(Debug, Clone, PartialEq)]
pub struct CookieSettings {
    pub width: usize,
    pub height: usize,
    pub scale: f64,
    pub rotation: f64,
}

impl CookieSettings {
    pub fn new(width: usize, height: usize, scale: f64, rotation: f64) -> Result<Self> {
        if width == 0 || height == 0 || !scale.is_finite() || scale <= 0.0
            || !rotation.is_finite() {
            return Err(KeystoneError::invalid("light-cookie settings are invalid"));
        }
        Ok(Self { width, height, scale, rotation })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "scale": self.scale, "rotation": self.rotation})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("scale").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("rotation").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "scale": self.scale})
    }
}

/// Fixed-step cookie attenuation field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct CookieRuntime {
    settings: CookieSettings,
    attenuation: Vec<f32>,
    tick: u64,
}

impl CookieRuntime {
    pub fn new(settings: CookieSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        let rotation = settings.rotation;
        let mut runtime = Self { settings, attenuation: vec![0.0; texels], tick: 0 };
        runtime.step(rotation)?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &CookieSettings { &self.settings }
    pub fn attenuation(&self) -> &[f32] { &self.attenuation }
    pub fn rotation(&self) -> f64 { self.settings.rotation }

    pub fn step(&mut self, rotation: f64) -> Result<Value> {
        if !rotation.is_finite() {
            return Err(KeystoneError::invalid("cookie rotation must be finite"));
        }
        let mut settings = self.settings.clone();
        settings.rotation = rotation;
        let s = &settings;
        let tau = std::f64::consts::TAU;
        let cos = rotation.cos();
        let sin = rotation.sin();
        for y in 0..s.height {
            for x in 0..s.width {
                let u = x as f64 / s.width as f64 - 0.5;
                let v = y as f64 / s.height as f64 - 0.5;
                let rx = u * cos - v * sin;
                let ry = u * sin + v * cos;
                let radial = 1.0 - (rx * rx + ry * ry).sqrt().min(1.0);
                let pattern = 0.6 + 0.4 * (rx * s.scale * tau).cos() * (ry * s.scale * tau).cos();
                self.attenuation[y * s.width + x] = (radial * pattern).clamp(0.0, 1.0) as f32;
            }
        }
        self.settings = settings;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "attenuation": self.attenuation, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = CookieSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("cookie settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(attenuation) = value.get("attenuation").and_then(Value::as_array) {
            if attenuation.len() != runtime.attenuation.len() {
                return Err(KeystoneError::invalid("cookie attenuation has wrong size"));
            }
            for (index, entry) in attenuation.iter().enumerate() {
                runtime.attenuation[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cookie attenuation must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "scale": self.settings.scale,
            "rotation": self.settings.rotation, "texels": self.attenuation.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_nonfinite_rotation() {
        let mut runtime = CookieRuntime::new(
            CookieSettings::new(4, 4, 2.0, 0.25).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_zero_scale() {
        assert!(CookieSettings::new(4, 4, 0.0, 0.25).is_err());
    }
}
