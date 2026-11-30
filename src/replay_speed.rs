//! Deterministic, CPU-only replay playback speed control.
//!
//! Speed keys are stored in ascending tick order and applied when the runtime
//! steps off their tick. Two runtimes fed the same keys and steps always
//! produce identical reports and JSON snapshots.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One immutable playback speed change scheduled at a replay tick.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeedKey {
    pub tick: u64,
    pub speed: f64,
}

impl SpeedKey {
    pub fn to_json(&self) -> Value {
        json!({ "tick": self.tick, "speed": self.speed })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("speed key needs a tick"))?;
        let speed = value.get("speed").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("speed key needs a numeric speed"))?;
        Ok(Self { tick, speed })
    }
}

/// Validated speed bounds and key capacity.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeedSettings {
    pub min_speed: f64,
    pub max_speed: f64,
    pub max_keys: usize,
}

impl SpeedSettings {
    pub fn new(min_speed: f64, max_speed: f64, max_keys: usize) -> Result<Self> {
        if !min_speed.is_finite() || !max_speed.is_finite()
            || min_speed <= 0.0 || max_speed < min_speed {
            return Err(KeystoneError::invalid(
                "speed bounds must be finite with 0 < min_speed <= max_speed"));
        }
        if max_keys == 0 {
            return Err(KeystoneError::invalid("speed max_keys must be positive"));
        }
        Ok(Self { min_speed, max_speed, max_keys })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "min_speed": self.min_speed,
            "max_speed": self.max_speed,
            "max_keys": self.max_keys,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let min_speed = value.get("min_speed").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("speed settings need min_speed"))?;
        let max_speed = value.get("max_speed").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("speed settings need max_speed"))?;
        let max_keys = value.get("max_keys").and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| KeystoneError::invalid("speed settings need max_keys"))?;
        Self::new(min_speed, max_speed, max_keys)
    }

    pub fn report(&self) -> Value {
        json!({
            "min_speed": self.min_speed,
            "max_speed": self.max_speed,
        })
    }
}

/// Fixed-tick playback speed runtime with replayable state.
pub struct SpeedRuntime {
    settings: SpeedSettings,
    keys: Vec<SpeedKey>,
    current: f64,
    position: f64,
    tick: u64,
}

impl SpeedRuntime {
    pub fn new(settings: SpeedSettings) -> Self {
        let current = if 1.0 < settings.min_speed {
            settings.min_speed
        } else if 1.0 > settings.max_speed {
            settings.max_speed
        } else {
            1.0
        };
        Self { settings, keys: Vec::new(), current, position: 0.0, tick: 0 }
    }

    pub fn settings(&self) -> &SpeedSettings { &self.settings }

    pub fn keys(&self) -> &[SpeedKey] { &self.keys }

    pub fn current(&self) -> f64 { self.current }

    pub fn position(&self) -> f64 { self.position }

    /// Schedule a speed at a tick; keys stay sorted and ticks stay unique.
    pub fn set_key(&mut self, tick: u64, speed: f64) -> Result<()> {
        if !speed.is_finite()
            || speed < self.settings.min_speed || speed > self.settings.max_speed {
            return Err(KeystoneError::invalid(
                "speed must be finite and within [min_speed, max_speed]"));
        }
        if self.keys.iter().any(|key| key.tick == tick) {
            return Err(KeystoneError::invalid("speed key tick already exists"));
        }
        if self.keys.len() >= self.settings.max_keys {
            return Err(KeystoneError::state("speed key capacity reached"));
        }
        let index = self.keys
            .binary_search_by_key(&tick, |key| key.tick)
            .unwrap_or_else(|position| position);
        self.keys.insert(index, SpeedKey { tick, speed });
        Ok(())
    }

    /// Apply the latest key at or before the current tick, then advance one tick.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("speed step dt must be positive and finite"));
        }
        let next_tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("speed tick overflow"))?;
        let current = self.keys.iter().rev()
            .find(|key| key.tick <= self.tick)
            .map_or(self.current, |key| key.speed);
        let position = self.position + dt * current;
        if !position.is_finite() {
            return Err(KeystoneError::state("speed position overflow"));
        }
        self.current = current;
        self.position = position;
        self.tick = next_tick;
        Ok(self.report())
    }

    /// Jump to a replay position without changing the tick or speed.
    pub fn seek(&mut self, position: f64) -> Result<()> {
        if !position.is_finite() || position < 0.0 {
            return Err(KeystoneError::invalid("speed seek position must be finite and non-negative"));
        }
        self.position = position;
        Ok(())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "position": self.position,
            "speed": self.current,
            "keys": self.keys.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "keys": self.keys.iter().map(SpeedKey::to_json).collect::<Vec<_>>(),
            "current": self.current,
            "position": self.position,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("speed state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported speed schema: {schema}")));
        }
        let settings = SpeedSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("speed state needs settings"))?,
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("keys").and_then(Value::as_array) {
            for entry in entries {
                let key = SpeedKey::from_json(entry)?;
                runtime.set_key(key.tick, key.speed)?;
            }
        }
        let current = value.get("current").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("speed state needs a current speed"))?;
        if !current.is_finite()
            || current < runtime.settings.min_speed || current > runtime.settings.max_speed {
            return Err(KeystoneError::invalid("speed state has an out-of-range current speed"));
        }
        let position = value.get("position").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("speed state needs a position"))?;
        if !position.is_finite() || position < 0.0 {
            return Err(KeystoneError::invalid("speed state has an invalid position"));
        }
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("speed state needs a tick"))?;
        runtime.current = current;
        runtime.position = position;
        runtime.tick = tick;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_range() {
        assert!(SpeedSettings::new(0.0, 4.0, 8).is_err());
        assert!(SpeedSettings::new(-1.0, 4.0, 8).is_err());
        assert!(SpeedSettings::new(2.0, 1.0, 8).is_err());
        assert!(SpeedSettings::new(f64::NAN, 4.0, 8).is_err());
        assert!(SpeedSettings::new(0.25, f64::INFINITY, 8).is_err());
        assert!(SpeedSettings::new(0.25, 4.0, 0).is_err());
        let settings = SpeedSettings::new(0.25, 4.0, 8).unwrap();
        assert_eq!(settings.report()["min_speed"], 0.25);
        assert_eq!(settings.report()["max_speed"], 4.0);
        assert_eq!(SpeedSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn speed_keys_change_position() {
        let mut runtime = SpeedRuntime::new(SpeedSettings::new(0.25, 4.0, 4).unwrap());
        assert_eq!(runtime.current(), 1.0);
        assert_eq!(runtime.position(), 0.0);
        runtime.set_key(2, 0.5).unwrap();
        runtime.set_key(0, 2.0).unwrap();
        let ticks: Vec<u64> = runtime.keys().iter().map(|key| key.tick).collect();
        assert_eq!(ticks, vec![0, 2]);
        assert!(runtime.set_key(0, 3.0).is_err());
        assert!(runtime.set_key(1, 8.0).is_err());
        assert!(runtime.step(0.0).is_err());

        let first = runtime.step(1.0).unwrap();
        assert_eq!(first["speed"], 2.0);
        assert_eq!(runtime.position(), 2.0);
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.position(), 4.0);
        let third = runtime.step(1.0).unwrap();
        assert_eq!(third["speed"], 0.5);
        assert_eq!(third["position"], 4.5);
        assert_eq!(third["tick"], 3);
        assert_eq!(third["keys"], 2);

        assert!(runtime.seek(-1.0).is_err());
        assert!(runtime.seek(f64::NAN).is_err());
        runtime.seek(7.5).unwrap();
        assert_eq!(runtime.position(), 7.5);

        let restored = SpeedRuntime::from_json(&runtime.to_json()).unwrap();
        assert_eq!(restored.report(), runtime.report());
        assert_eq!(restored.keys(), runtime.keys());
        assert_eq!(restored.to_json(), runtime.to_json());

        let mut capped = SpeedRuntime::new(SpeedSettings::new(0.25, 4.0, 1).unwrap());
        capped.set_key(0, 1.0).unwrap();
        assert!(capped.set_key(1, 1.0).is_err());
    }
}
