//! Deterministic, CPU-only lag compensation history with capped replayable snapshots.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One immutable snapshot in the retained lag compensation history.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub tick: u64,
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

fn finite_f64_field(value: &Value, key: &str) -> Result<f64> {
    let raw = value.get(key).and_then(Value::as_f64)
        .ok_or_else(|| KeystoneError::invalid(format!("lag snapshot needs {key}")))?;
    if !raw.is_finite() {
        return Err(KeystoneError::invalid(format!("lag snapshot {key} must be finite")));
    }
    Ok(raw)
}

impl Snapshot {
    fn new(tick: u64, id: u64, x: f64, y: f64, z: f64) -> Self {
        Self { tick, id, x, y, z }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "id": self.id,
            "x": self.x,
            "y": self.y,
            "z": self.z,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("lag snapshot needs a tick"))?;
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("lag snapshot needs an id"))?;
        Ok(Self::new(
            tick,
            id,
            finite_f64_field(value, "x")?,
            finite_f64_field(value, "y")?,
            finite_f64_field(value, "z")?,
        ))
    }
}

/// Fixed capacities for retained snapshots and the allowed rewind window.
#[derive(Debug, Clone, PartialEq)]
pub struct LagSettings {
    pub max_snapshots: usize,
    pub max_rewind: u64,
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("lag settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("lag {key} is too large")))
}

fn u64_field(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("lag settings need {key}")))
}

impl LagSettings {
    pub fn new(max_snapshots: usize, max_rewind: u64) -> Result<Self> {
        if max_snapshots == 0 || max_rewind == 0 {
            return Err(KeystoneError::invalid("lag capacities must be positive"));
        }
        Ok(Self { max_snapshots, max_rewind })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_snapshots": self.max_snapshots, "max_rewind": self.max_rewind})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(usize_field(value, "max_snapshots")?, u64_field(value, "max_rewind")?)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// Fixed-step lag compensation state. Snapshots are appended at the current
/// tick and evicted oldest-first when the configured capacity is reached.
pub struct LagRuntime {
    settings: LagSettings,
    history: Vec<Snapshot>,
    tick: u64,
}

impl LagRuntime {
    pub fn new(settings: LagSettings) -> Self {
        Self { settings, history: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &LagSettings { &self.settings }

    pub fn history(&self) -> &[Snapshot] { &self.history }

    /// Append a finite snapshot at the current tick, evicting the oldest on
    /// overflow so the retained history stays bounded.
    pub fn record(&mut self, id: u64, x: f64, y: f64, z: f64) -> Result<()> {
        if ![x, y, z].iter().all(|coordinate| coordinate.is_finite()) {
            return Err(KeystoneError::invalid("lag snapshot coordinates must be finite"));
        }
        if self.history.len() >= self.settings.max_snapshots {
            self.history.remove(0);
        }
        self.history.push(Snapshot::new(self.tick, id, x, y, z));
        Ok(())
    }

    /// Return the newest snapshot taken at or before the target tick derived
    /// from ticks_ago, or None when that point was already evicted.
    pub fn rewind(&self, ticks_ago: u64) -> Result<Option<Snapshot>> {
        if ticks_ago > self.settings.max_rewind {
            return Err(KeystoneError::invalid("lag rewind exceeds configured bound"));
        }
        let target = self.tick.saturating_sub(ticks_ago);
        Ok(self.history.iter().rev().find(|snapshot| snapshot.tick <= target).cloned())
    }

    /// Advance the simulation clock by one deterministic step.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("lag step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "snapshots": self.history.len(),
            "oldest": self.history.first().map(|snapshot| snapshot.tick),
            "newest": self.history.last().map(|snapshot| snapshot.tick),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "history": self.history.iter().map(Snapshot::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("lag state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported lag schema: {schema}")));
        }
        let settings = LagSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("lag state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("history").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_snapshots {
                return Err(KeystoneError::invalid("lag history exceeds capacity"));
            }
            for entry in entries {
                runtime.history.push(Snapshot::from_json(entry)?);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("lag state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(LagSettings::new(0, 4).is_err());
        assert!(LagSettings::new(4, 0).is_err());
        assert!(LagSettings::new(1, 1).is_ok());
    }

    #[test]
    fn rewind_is_bounded() {
        let mut runtime = LagRuntime::new(LagSettings::new(8, 2).unwrap());
        assert!(runtime.rewind(0).unwrap().is_none());
        runtime.record(7, 1.0, 2.0, 3.0).unwrap();
        runtime.step(0.5).unwrap();
        runtime.record(7, 4.0, 5.0, 6.0).unwrap();
        runtime.step(0.5).unwrap();
        let found = runtime.rewind(1).unwrap().expect("snapshot at tick 1");
        assert_eq!(found, Snapshot { tick: 1, id: 7, x: 4.0, y: 5.0, z: 6.0 });
        assert_eq!(runtime.rewind(2).unwrap().map(|snapshot| snapshot.tick), Some(0));
        assert!(runtime.rewind(3).is_err());
    }
}
