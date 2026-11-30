//! Deterministic lightning strike scheduler (CPU-only, no GPU path).
//!
//! Strikes are emitted on a fixed tick interval from a seeded LCG. State is a
//! plain JSON document so two runtimes fed the same steps replay identically.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const SCHEMA_VERSION: u64 = 1;
const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const LCG_INCREMENT: u64 = 1_442_695_040_888_963_407;

fn u64_field(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("lightning state needs {key}")))
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = u64_field(value, key)?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("lightning {key} is too large")))
}

fn f64_field(value: &Value, key: &str) -> Result<f64> {
    let raw = value.get(key).and_then(Value::as_f64)
        .ok_or_else(|| KeystoneError::invalid(format!("lightning strike needs {key}")))?;
    if !raw.is_finite() {
        return Err(KeystoneError::invalid(format!("lightning strike {key} must be finite")));
    }
    Ok(raw)
}

/// Immutable strike parameters, shared by settings and runtime snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct LightningSettings {
    pub max_strikes: usize,
    pub seed: u64,
    pub interval: u64,
}

impl LightningSettings {
    pub fn new(max_strikes: usize, seed: u64, interval: u64) -> Result<Self> {
        if max_strikes == 0 {
            return Err(KeystoneError::invalid("lightning max_strikes must be positive"));
        }
        if interval == 0 {
            return Err(KeystoneError::invalid("lightning interval must be positive"));
        }
        Ok(Self { max_strikes, seed, interval })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_strikes": self.max_strikes,
            "seed": self.seed,
            "interval": self.interval,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(usize_field(value, "max_strikes")?, value.get("seed").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("lightning settings need seed"))?,
            u64_field(value, "interval")?)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable lightning strike record.
#[derive(Debug, Clone, PartialEq)]
pub struct LightningStrike {
    pub id: u64,
    pub tick: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub intensity: f64,
}

impl LightningStrike {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "tick": self.tick,
            "x": self.x,
            "y": self.y,
            "z": self.z,
            "intensity": self.intensity,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            id: u64_field(value, "id")?,
            tick: u64_field(value, "tick")?,
            x: f64_field(value, "x")?,
            y: f64_field(value, "y")?,
            z: f64_field(value, "z")?,
            intensity: f64_field(value, "intensity")?,
        })
    }
}

/// Fixed-step scheduler with a capped FIFO strike log and replayable LCG state.
pub struct LightningRuntime {
    settings: LightningSettings,
    state: u64,
    strikes: Vec<LightningStrike>,
    next_id: u64,
    tick: u64,
}

impl LightningRuntime {
    pub fn new(settings: LightningSettings) -> Self {
        Self { state: settings.seed, settings, strikes: Vec::new(), next_id: 1, tick: 0 }
    }

    pub fn settings(&self) -> &LightningSettings { &self.settings }

    pub fn strikes(&self) -> &[LightningStrike] { &self.strikes }

    pub fn next_id(&self) -> u64 { self.next_id }

    pub fn tick(&self) -> u64 { self.tick }

    /// Advance one LCG step with wrapping arithmetic and return the raw word.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(LCG_MULTIPLIER)
            .wrapping_add(LCG_INCREMENT);
        self.state
    }

    /// Map the next LCG word into [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() as f64) / (u64::MAX as f64)
    }

    /// Advance one deterministic step. Strikes land on exact tick multiples of
    /// the configured interval and are retained newest-last.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("lightning step must be positive and finite"));
        }
        self.tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::invalid("lightning tick overflow"))?;
        if self.tick % self.settings.interval == 0
            && self.strikes.len() < self.settings.max_strikes {
            let x = self.unit() * 2.0 - 1.0;
            let y = self.unit() * 2.0 - 1.0;
            let z = self.unit() * 2.0 - 1.0;
            let intensity = self.unit();
            self.strikes.push(LightningStrike {
                id: self.next_id,
                tick: self.tick,
                x,
                y,
                z,
                intensity,
            });
            self.next_id = self.next_id.checked_add(1)
                .ok_or_else(|| KeystoneError::invalid("lightning strike id overflow"))?;
            if self.strikes.len() > self.settings.max_strikes {
                self.strikes.remove(0);
            }
        }
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "strikes": self.strikes.len(),
            "next_id": self.next_id,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "state": self.state,
            "strikes": self.strikes.iter().map(LightningStrike::to_json).collect::<Vec<_>>(),
            "next_id": self.next_id,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = u64_field(value, "schema")?;
        if schema != SCHEMA_VERSION {
            return Err(KeystoneError::invalid(format!("unsupported lightning schema: {schema}")));
        }
        let settings_value = value.get("settings")
            .ok_or_else(|| KeystoneError::invalid("lightning state needs settings"))?;
        let settings = LightningSettings::from_json(settings_value)?;
        let state = u64_field(value, "state")?;
        let next_id = u64_field(value, "next_id")?;
        let tick = u64_field(value, "tick")?;
        let entries = value.get("strikes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("lightning state needs strikes"))?;
        if entries.len() > settings.max_strikes {
            return Err(KeystoneError::invalid("lightning strikes exceed capacity"));
        }
        let mut runtime = Self { settings, state, strikes: Vec::new(), next_id, tick };
        let mut previous_id = 0u64;
        for entry in entries {
            let strike = LightningStrike::from_json(entry)?;
            if strike.id <= previous_id {
                return Err(KeystoneError::invalid("lightning strike ids must be unique and sorted"));
            }
            if strike.id >= next_id {
                return Err(KeystoneError::invalid("lightning strike id must be below next_id"));
            }
            if strike.tick > tick {
                return Err(KeystoneError::invalid("lightning strike tick is in the future"));
            }
            previous_id = strike.id;
            runtime.strikes.push(strike);
        }
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_interval() {
        assert!(LightningSettings::new(8, 7, 0).is_err());
        assert!(LightningSettings::new(0, 7, 2).is_err());
        assert!(LightningSettings::new(8, 7, 2).is_ok());
        let json = json!({"max_strikes": 8, "seed": 7, "interval": 0});
        assert!(LightningSettings::from_json(&json).is_err());
    }

    #[test]
    fn strikes_are_deterministic() {
        let mut first = LightningRuntime::new(LightningSettings::new(8, 7, 2).unwrap());
        let mut second = LightningRuntime::new(LightningSettings::new(8, 7, 2).unwrap());
        for runtime in [&mut first, &mut second] {
            for _ in 0..5 {
                runtime.step(0.5).unwrap();
            }
        }
        assert_eq!(first.report(), second.report());
        assert_eq!(first.to_json(), second.to_json());
        assert_eq!(first.report()["tick"], 5);
        assert_eq!(first.strikes().len(), 2);
        assert_eq!(first.next_id(), 3);
        let strike = &first.strikes()[0];
        assert_eq!((strike.id, strike.tick), (1, 2));
        assert!((-1.0..=1.0).contains(&strike.x));
        assert!((0.0..=1.0).contains(&strike.intensity));
        let replay = LightningRuntime::from_json(&first.to_json()).unwrap();
        assert_eq!(replay.to_json(), first.to_json());
    }
}
