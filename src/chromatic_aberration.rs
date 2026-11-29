//! Deterministic chromatic aberration with replayable channel offsets.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable chromatic-aberration settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromaticSettings {
    pub width: usize,
    pub height: usize,
    pub strength: f64,
    pub radial: bool,
}

impl ChromaticSettings {
    pub fn new(width: usize, height: usize, strength: f64, radial: bool) -> Result<Self> {
        if width == 0 || height == 0 || !strength.is_finite() || strength < 0.0 {
            return Err(KeystoneError::invalid("chromatic settings are invalid"));
        }
        Ok(Self { width, height, strength, radial })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "strength": self.strength, "radial": self.radial})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("strength").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("radial").and_then(Value::as_bool).unwrap_or(false),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "strength": self.strength})
    }
}

/// Fixed-step channel-offset field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromaticRuntime {
    settings: ChromaticSettings,
    strength: f64,
    offsets: Vec<(f32, f32)>,
    tick: u64,
}

impl ChromaticRuntime {
    pub fn new(settings: ChromaticSettings) -> Result<Self> {
        let texels = settings.width * settings.height;
        let strength = settings.strength;
        let mut runtime = Self { settings, strength, offsets: vec![(0.0, 0.0); texels], tick: 0 };
        runtime.rebuild()?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &ChromaticSettings { &self.settings }
    pub fn offsets(&self) -> &[(f32, f32)] { &self.offsets }
    pub fn strength(&self) -> f64 { self.strength }

    fn rebuild(&mut self) -> Result<()> {
        if !self.strength.is_finite() || self.strength < 0.0 {
            return Err(KeystoneError::invalid("chromatic strength must be finite"));
        }
        let s = &self.settings;
        for y in 0..s.height {
            for x in 0..s.width {
                let dx = if s.radial { x as f64 / s.width as f64 - 0.5 } else { 1.0 };
                let dy = if s.radial { y as f64 / s.height as f64 - 0.5 } else { 0.0 };
                self.offsets[y * s.width + x] = ((dx * self.strength) as f32, (dy * self.strength) as f32);
            }
        }
        Ok(())
    }

    pub fn step(&mut self, strength: f64) -> Result<Value> {
        if !strength.is_finite() || strength < 0.0 {
            return Err(KeystoneError::invalid("chromatic strength must be finite"));
        }
        self.strength = strength;
        self.rebuild()?;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "strength": self.strength,
            "offsets": self.offsets.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
            "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ChromaticSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("chromatic settings required"))?)?;
        let strength = value.get("strength").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let mut runtime = Self::new(settings)?;
        runtime.step(strength)?;
        if let Some(offsets) = value.get("offsets").and_then(Value::as_array) {
            if offsets.len() != runtime.offsets.len() {
                return Err(KeystoneError::invalid("chromatic offsets have wrong size"));
            }
            for (index, entry) in offsets.iter().enumerate() {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("chromatic offset must be a pair"))?;
                if pair.len() != 2 { return Err(KeystoneError::invalid("chromatic offset needs two axes")); }
                runtime.offsets[index] = (
                    pair[0].as_f64().unwrap_or(0.0) as f32,
                    pair[1].as_f64().unwrap_or(0.0) as f32,
                );
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "strength": self.strength,
            "texels": self.offsets.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_strength() {
        let mut runtime = ChromaticRuntime::new(
            ChromaticSettings::new(4, 4, 0.5, true).unwrap()).unwrap();
        assert!(runtime.step(-1.0).is_err());
    }

    #[test]
    fn settings_reject_zero_dimensions() {
        assert!(ChromaticSettings::new(0, 4, 0.5, true).is_err());
    }
}
