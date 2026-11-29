//! Deterministic CPU-only 2D fog of war with replayable visibility state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable fog-of-war settings.
#[derive(Debug, Clone, PartialEq)]
pub struct FogSettings {
    pub width: usize,
    pub height: usize,
    pub reveal_radius: f64,
    pub fade_per_tick: f64,
    pub seen_threshold: f64,
}

impl FogSettings {
    pub fn new(
        width: usize, height: usize, reveal_radius: f64, fade_per_tick: f64,
        seen_threshold: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0
            || !reveal_radius.is_finite() || reveal_radius <= 0.0
            || !fade_per_tick.is_finite() || !(0.0..=1.0).contains(&fade_per_tick)
            || !seen_threshold.is_finite() || !(0.0..=1.0).contains(&seen_threshold) {
            return Err(KeystoneError::invalid("fog of war settings are invalid"));
        }
        Ok(Self { width, height, reveal_radius, fade_per_tick, seen_threshold })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "reveal_radius": self.reveal_radius, "fade_per_tick": self.fade_per_tick,
            "seen_threshold": self.seen_threshold})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("reveal_radius").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("fade_per_tick").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("seen_threshold").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "reveal_radius": self.reveal_radius})
    }
}

/// Fixed-grid fog-of-war state with replayable reveal and fade evolution.
#[derive(Debug, Clone, PartialEq)]
pub struct FogRuntime {
    settings: FogSettings,
    visibility: Vec<f32>,
    explored: Vec<f32>,
    tick: u64,
}

impl FogRuntime {
    pub fn new(settings: FogSettings) -> Result<Self> {
        let texels = settings.width.checked_mul(settings.height)
            .ok_or_else(|| KeystoneError::invalid("fog of war dimensions overflow"))?;
        Ok(Self {
            settings,
            visibility: vec![0.0; texels],
            explored: vec![0.0; texels],
            tick: 0,
        })
    }

    pub fn settings(&self) -> &FogSettings { &self.settings }
    pub fn visibility(&self) -> &[f32] { &self.visibility }
    pub fn explored(&self) -> &[f32] { &self.explored }

    /// Reveal a circular area. Strength falls off linearly with distance and
    /// only ever raises the current visibility and the permanent explored map.
    pub fn reveal(&mut self, x: f64, y: f64) -> Result<()> {
        if !x.is_finite() || !y.is_finite() {
            return Err(KeystoneError::invalid("fog of war reveal coordinates must be finite"));
        }
        let radius = self.settings.reveal_radius;
        for row in 0..self.settings.height {
            for col in 0..self.settings.width {
                let dx = col as f64 - x;
                let dy = row as f64 - y;
                let distance = (dx * dx + dy * dy).sqrt();
                let strength = (1.0 - distance / radius).clamp(0.0, 1.0) as f32;
                let index = row * self.settings.width + col;
                if strength > self.visibility[index] { self.visibility[index] = strength; }
                if strength > self.explored[index] { self.explored[index] = strength; }
            }
        }
        Ok(())
    }

    /// Fade current visibility; explored cells stay remembered forever.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("fog of war step must be positive and finite"));
        }
        let factor = 1.0 - self.settings.fade_per_tick * dt;
        for value in &mut self.visibility {
            *value = ((*value as f64) * factor).max(0.0) as f32;
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "visibility": self.visibility, "explored": self.explored,
            "tick": self.tick})
    }

    fn read_field(value: &Value, key: &str, expected: usize) -> Result<Vec<f32>> {
        let array = value.get(key).and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("fog of war field is required"))?;
        if array.len() != expected {
            return Err(KeystoneError::invalid("fog of war field has the wrong size"));
        }
        array.iter().map(|entry| entry.as_f64()
            .ok_or_else(|| KeystoneError::invalid("fog of war field must be numeric"))
            .map(|number| number as f32)).collect()
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = FogSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("fog of war settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        let expected = runtime.visibility.len();
        runtime.visibility = Self::read_field(value, "visibility", expected)?;
        runtime.explored = Self::read_field(value, "explored", expected)?;
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        let threshold = self.settings.seen_threshold as f32;
        json!({"schema": 1, "tick": self.tick,
            "visible": self.visibility.iter().filter(|value| **value >= threshold).count(),
            "explored": self.explored.iter().filter(|value| **value >= threshold).count(),
            "texels": self.visibility.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_radius() {
        assert!(FogSettings::new(8, 8, 0.0, 0.25, 0.3).is_err());
        assert!(FogSettings::new(8, 8, f64::NAN, 0.25, 0.3).is_err());
        assert!(FogSettings::new(0, 8, 4.0, 0.25, 0.3).is_err());
        assert!(FogSettings::new(8, 8, 4.0, 1.5, 0.3).is_err());
        assert!(FogSettings::new(8, 8, 4.0, 0.25, -0.1).is_err());
    }

    #[test]
    fn reveal_is_local() {
        let mut runtime = FogRuntime::new(FogSettings::new(16, 16, 3.0, 0.25, 0.3).unwrap()).unwrap();
        runtime.reveal(8.0, 8.0).unwrap();
        let index = 8 * 16 + 8;
        assert!(runtime.visibility()[index] > 0.0);
        assert_eq!(runtime.visibility()[0], 0.0);
        assert!(runtime.explored()[index] > 0.0);
        assert_eq!(runtime.explored()[0], 0.0);
        assert!(runtime.reveal(f64::NAN, 8.0).is_err());
    }
}
