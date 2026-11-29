//! Deterministic procedural scatter with replayable placement state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable scatter settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ScatterSettings {
    pub width: f64,
    pub height: f64,
    pub density: f64,
    pub seed: u64,
}

impl ScatterSettings {
    pub fn new(width: f64, height: f64, density: f64, seed: u64) -> Result<Self> {
        if !width.is_finite() || width <= 0.0 || !height.is_finite() || height <= 0.0
            || !density.is_finite() || density <= 0.0 || density > 1.0 {
            return Err(KeystoneError::invalid("scatter settings are invalid"));
        }
        Ok(Self { width, height, density, seed })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "density": self.density, "seed": self.seed})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("height").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("density").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "seed": self.seed})
    }
}

/// One scatter placement.
#[derive(Debug, Clone, PartialEq)]
pub struct ScatterPoint {
    pub x: f64,
    pub y: f64,
}

impl ScatterPoint {
    pub fn to_json(&self) -> Value { json!({"x": self.x, "y": self.y}) }

    pub fn from_json(value: &Value) -> Result<Self> {
        let x = value.get("x").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("scatter point needs x"))?;
        let y = value.get("y").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("scatter point needs y"))?;
        Ok(Self { x, y })
    }
}

/// Fixed-step jittered scatter field with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct ScatterRuntime {
    settings: ScatterSettings,
    points: Vec<ScatterPoint>,
    tick: u64,
}

impl ScatterRuntime {
    pub fn new(settings: ScatterSettings) -> Result<Self> {
        let seed = settings.seed;
        let mut runtime = Self { settings, points: Vec::new(), tick: 0 };
        runtime.step(seed)?;
        Ok(runtime)
    }

    pub fn settings(&self) -> &ScatterSettings { &self.settings }
    pub fn points(&self) -> &[ScatterPoint] { &self.points }

    fn hash(seed: u64, x: u32, y: u32, salt: u64) -> f64 {
        let mut state = seed ^ ((x as u64) << 32) ^ (y as u64) ^ salt.wrapping_mul(0x9E3779B97F4A7C15);
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 11) as f64 / 9007199254740992.0
    }

    pub fn step(&mut self, seed: u64) -> Result<Value> {
        let s = &self.settings;
        self.points.clear();
        let cells = 8u32;
        for y in 0..cells {
            for x in 0..cells {
                if Self::hash(seed, x, y, 1) >= s.density { continue; }
                let jitter_x = Self::hash(seed, x, y, 2);
                let jitter_y = Self::hash(seed, x, y, 3);
                self.points.push(ScatterPoint {
                    x: (x as f64 + jitter_x) / cells as f64 * s.width,
                    y: (y as f64 + jitter_y) / cells as f64 * s.height,
                });
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "points": self.points.iter().map(|point| point.to_json()).collect::<Vec<_>>(),
            "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ScatterSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("scatter settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(points) = value.get("points").and_then(Value::as_array) {
            runtime.points = points.iter().map(ScatterPoint::from_json).collect::<Result<Vec<_>>>()?;
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "seed": self.settings.seed,
            "points": self.points.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_density() {
        assert!(ScatterSettings::new(8.0, 8.0, 0.0, 17).is_err());
    }

    #[test]
    fn placements_are_bounded() {
        let runtime = ScatterRuntime::new(ScatterSettings::new(8.0, 8.0, 0.5, 17).unwrap()).unwrap();
        assert!(runtime.points().iter().all(|p| p.x >= 0.0 && p.x <= 8.0 && p.y >= 0.0 && p.y <= 8.0));
    }
}
