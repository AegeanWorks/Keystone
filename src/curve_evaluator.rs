//! Deterministic animation-style curve evaluator (CPU-only).
//!
//! Keys are stored in ascending time order; evaluation is a pure function of
//! the key array, so two runtimes built from the same keys always agree. The
//! interpolation stored on the left key governs the segment leaving it.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// How the segment starting at a key is sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveInterpolation {
    Linear,
    Step,
    Cubic,
}

impl CurveInterpolation {
    pub fn as_str(self) -> &'static str {
        match self {
            CurveInterpolation::Linear => "linear",
            CurveInterpolation::Step => "step",
            CurveInterpolation::Cubic => "cubic",
        }
    }

    pub fn from_str(text: &str) -> Result<Self> {
        match text {
            "linear" => Ok(CurveInterpolation::Linear),
            "step" => Ok(CurveInterpolation::Step),
            "cubic" => Ok(CurveInterpolation::Cubic),
            _ => Err(KeystoneError::invalid("unknown curve interpolation")),
        }
    }
}

/// One control point of the curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveKey {
    pub time: f64,
    pub value: f64,
    pub interp: CurveInterpolation,
}

impl CurveKey {
    pub fn to_json(&self) -> Value {
        json!({
            "time": self.time,
            "value": self.value,
            "interp": self.interp.as_str(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let time = value.get("time").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("curve key needs a numeric time"))?;
        let key_value = value.get("value").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("curve key needs a numeric value"))?;
        let interp = CurveInterpolation::from_str(
            value.get("interp").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("curve key needs an interp"))?,
        )?;
        Ok(Self { time, value: key_value, interp })
    }
}

/// Validated settings for a curve evaluator.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveSettings {
    pub curve_id: String,
    pub max_keys: usize,
    pub clamp: bool,
}

impl CurveSettings {
    pub fn new(curve_id: impl Into<String>, max_keys: usize, clamp: bool) -> Result<Self> {
        let curve_id = curve_id.into();
        if curve_id.trim().is_empty() {
            return Err(KeystoneError::invalid("curve id must not be blank"));
        }
        if max_keys == 0 {
            return Err(KeystoneError::invalid("curve max_keys must be positive"));
        }
        Ok(Self { curve_id, max_keys, clamp })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "curve_id": self.curve_id,
            "max_keys": self.max_keys,
            "clamp": self.clamp,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let curve_id = value.get("curve_id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("curve settings need a curve_id"))?;
        let max_keys = value.get("max_keys").and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| KeystoneError::invalid("curve settings need an integer max_keys"))?;
        let clamp = value.get("clamp").and_then(Value::as_bool).unwrap_or(true);
        Self::new(curve_id, max_keys, clamp)
    }

    pub fn report(&self) -> Value {
        json!({
            "curve_id": self.curve_id,
            "max_keys": self.max_keys,
        })
    }
}

/// Fixed-step deterministic curve runtime with a replayable key array.
#[derive(Debug, Clone)]
pub struct CurveRuntime {
    settings: CurveSettings,
    keys: Vec<CurveKey>,
    tick: u64,
}

impl CurveRuntime {
    pub fn new(settings: CurveSettings) -> Result<Self> {
        Ok(Self { settings, keys: Vec::new(), tick: 0 })
    }

    pub fn settings(&self) -> &CurveSettings { &self.settings }
    pub fn keys(&self) -> &[CurveKey] { &self.keys }

    /// Insert a key in ascending time order; duplicate times are rejected.
    pub fn add_key(&mut self, key: CurveKey) -> Result<()> {
        if !key.time.is_finite() || !key.value.is_finite()
            || key.time.abs() > 1e12 || key.value.abs() > 1e12 {
            return Err(KeystoneError::invalid("curve key time and value must be finite and bounded"));
        }
        if self.keys.len() >= self.settings.max_keys {
            return Err(KeystoneError::state("curve key capacity reached"));
        }
        if self.keys.iter().any(|existing| existing.time == key.time) {
            return Err(KeystoneError::invalid("curve key time already exists"));
        }
        let position = self.keys.iter().position(|existing| existing.time > key.time)
            .unwrap_or(self.keys.len());
        self.keys.insert(position, key);
        Ok(())
    }

    /// Sample the curve at a given time; the left key chooses the segment mode.
    pub fn evaluate(&self, time: f64) -> Result<f64> {
        if !time.is_finite() {
            return Err(KeystoneError::invalid("curve evaluation time must be finite"));
        }
        let first = self.keys.first()
            .ok_or_else(|| KeystoneError::state("curve has no keys"))?;
        let last = self.keys.last().expect("first key implies a last key");
        if time < first.time || time > last.time {
            if !self.settings.clamp {
                return Err(KeystoneError::state("curve time is outside the key range"));
            }
            return Ok(if time < first.time { first.value } else { last.value });
        }
        let index = self.keys.iter().position(|key| key.time == time).unwrap_or_else(|| {
            self.keys.iter().position(|key| key.time > time).unwrap_or(self.keys.len())
        });
        if self.keys.get(index).map(|key| key.time == time).unwrap_or(false) {
            return Ok(self.keys[index].value);
        }
        let left = &self.keys[index - 1];
        let right = &self.keys[index];
        let span = right.time - left.time;
        let raw = (time - left.time) / span;
        let factor = match left.interp {
            CurveInterpolation::Linear => raw,
            CurveInterpolation::Step => 0.0,
            CurveInterpolation::Cubic => {
                let t = raw.clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
        };
        let sampled = left.value + (right.value - left.value) * factor;
        if !sampled.is_finite() {
            return Err(KeystoneError::state("curve sample is not finite"));
        }
        Ok(sampled)
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("curve dt must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "keys": self.keys.len(),
            "curve_id": self.settings.curve_id,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "keys": self.keys.iter().map(CurveKey::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        if let Some(schema) = value.get("schema").and_then(Value::as_u64) {
            if schema != 1 {
                return Err(KeystoneError::invalid("unsupported curve schema"));
            }
        }
        let settings = CurveSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("curve runtime needs settings"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        if let Some(keys) = value.get("keys").and_then(Value::as_array) {
            for key in keys {
                runtime.add_key(CurveKey::from_json(key)?)?;
            }
        }
        if let Some(tick) = value.get("tick").and_then(Value::as_u64) {
            runtime.tick = tick;
        }
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_empty_id() {
        assert!(CurveSettings::new("", 16, true).is_err());
        assert!(CurveSettings::new("   ", 16, true).is_err());
        assert!(CurveSettings::new("speed", 0, true).is_err());
        let settings = CurveSettings::new("speed", 16, true).unwrap();
        assert_eq!(settings.report()["curve_id"], "speed");
        assert_eq!(CurveSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn evaluate_is_monotone() {
        let mut runtime = CurveRuntime::new(CurveSettings::new("speed", 16, true).unwrap()).unwrap();
        for (index, interp) in [
            CurveInterpolation::Linear,
            CurveInterpolation::Step,
            CurveInterpolation::Cubic,
        ].into_iter().enumerate() {
            runtime.add_key(CurveKey {
                time: index as f64 * 2.0,
                value: index as f64,
                interp,
            }).unwrap();
        }
        let mut previous = f64::NEG_INFINITY;
        for sample in 0..=80 {
            let time = sample as f64 / 10.0 - 1.0;
            let value = runtime.evaluate(time).unwrap();
            assert!(value.is_finite());
            assert!(value >= previous, "curve regressed at {time}");
            previous = value;
        }
    }
}
