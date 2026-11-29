//! Deterministic analytic sky luminance with replayable settings.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable atmosphere scattering settings.
#[derive(Debug, Clone, PartialEq)]
pub struct AtmosphereSettings {
    pub width: usize,
    pub height: usize,
    pub rayleigh: f64,
    pub turbidity: f64,
    pub sun: f64,
}

impl AtmosphereSettings {
    pub fn new(
        width: usize, height: usize, rayleigh: f64, turbidity: f64, sun: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !rayleigh.is_finite() || rayleigh < 0.0
            || !turbidity.is_finite() || turbidity < 0.0
            || !sun.is_finite() {
            return Err(KeystoneError::invalid("atmosphere settings are invalid"));
        }
        Ok(Self { width, height, rayleigh, turbidity, sun })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "rayleigh": self.rayleigh,
            "turbidity": self.turbidity, "sun": self.sun})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("rayleigh").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("turbidity").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("sun").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "turbidity": self.turbidity})
    }
}

/// Fixed-step sky luminance field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct AtmosphereRuntime {
    settings: AtmosphereSettings,
    luminance: Vec<f32>,
    tick: u64,
}

impl AtmosphereRuntime {
    pub fn new(settings: AtmosphereSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        Ok(Self { settings, luminance: vec![0.0; texels], tick: 0 })
    }

    pub fn settings(&self) -> &AtmosphereSettings { &self.settings }
    pub fn luminance(&self) -> &[f32] { &self.luminance }
    pub fn sun(&self) -> f64 { self.settings.sun }

    pub fn step(&mut self, sun: f64) -> Result<Value> {
        if !sun.is_finite() {
            return Err(KeystoneError::invalid("sun elevation must be finite"));
        }
        let mut settings = self.settings.clone();
        settings.sun = sun;
        let s = &settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let elevation = y as f64 / s.height as f64 * 1.2 - 0.1;
                let alignment = (elevation - sun).abs();
                let scatter = s.rayleigh * (-s.turbidity * alignment).exp();
                let disc = (-((sun - elevation) * 8.0).powi(2)).exp() * 0.6;
                self.luminance[y * s.width + x] = (scatter * 0.5 + disc).clamp(0.0, 1.0) as f32;
            }
        }
        self.settings = settings;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "luminance": self.luminance, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = AtmosphereSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("atmosphere settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(luminance) = value.get("luminance").and_then(Value::as_array) {
            if luminance.len() != runtime.luminance.len() {
                return Err(KeystoneError::invalid("atmosphere luminance has wrong size"));
            }
            for (index, entry) in luminance.iter().enumerate() {
                runtime.luminance[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("atmosphere luminance must be numeric"))? as f32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "turbidity": self.settings.turbidity,
            "texels": self.luminance.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_nonfinite_sun() {
        let mut runtime = AtmosphereRuntime::new(
            AtmosphereSettings::new(4, 4, 0.5, 2.0, 0.3).unwrap()).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
    }

    #[test]
    fn settings_reject_negative_turbidity() {
        assert!(AtmosphereSettings::new(4, 4, 0.5, -1.0, 0.3).is_err());
    }
}
