//! Deterministic, CPU-only AI blackboard with TTL-expiring numeric facts.
//!
//! State is a sorted map of facts plus an append-only, FIFO-capped event log.
//! No wall clock, GPU device or native code is consulted: two runtimes fed the
//! same writes and steps always report and serialize identically. This
//! complements behavior_tree's boolean, stateless blackboard.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// One numeric fact, readable while valid_after_tick is ahead of the tick.
#[derive(Debug, Clone, PartialEq)]
pub struct BlackboardEntry {
    pub key: String,
    pub value: f64,
    pub valid_after_tick: u64,
}

impl BlackboardEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "key": self.key,
            "value": self.value,
            "valid_after_tick": self.valid_after_tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let key = value.get("key").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("blackboard entry needs a key"))?;
        if key.trim().is_empty() {
            return Err(KeystoneError::invalid("blackboard entry key must be non-blank"));
        }
        let entry_value = value.get("value").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("blackboard entry needs a value"))?;
        if !entry_value.is_finite() {
            return Err(KeystoneError::invalid("blackboard entry value must be finite"));
        }
        let valid_after_tick = value.get("valid_after_tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("blackboard entry needs valid_after_tick"))?;
        Ok(Self { key: key.to_string(), value: entry_value, valid_after_tick })
    }
}

/// Validated bounds for a blackboard runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct BlackboardSettings {
    pub max_entries: usize,
    pub max_history: usize,
}

impl BlackboardSettings {
    pub fn new(max_entries: usize, max_history: usize) -> Result<Self> {
        if max_entries == 0 {
            return Err(KeystoneError::invalid("blackboard max_entries must be positive"));
        }
        if max_history == 0 {
            return Err(KeystoneError::invalid("blackboard max_history must be positive"));
        }
        Ok(Self { max_entries, max_history })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_entries": self.max_entries, "max_history": self.max_history})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_entries = value.get("max_entries").and_then(Value::as_u64)
            .and_then(|raw| usize::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("blackboard settings need max_entries"))?;
        let max_history = value.get("max_history").and_then(Value::as_u64)
            .and_then(|raw| usize::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("blackboard settings need max_history"))?;
        Self::new(max_entries, max_history)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One recorded blackboard mutation, tagged with the tick it happened on.
#[derive(Debug, Clone, PartialEq)]
pub struct BlackboardEvent {
    pub tick: u64,
    pub key: String,
    pub value: f64,
    pub kind: String,
}

impl BlackboardEvent {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "key": self.key,
            "value": self.value,
            "kind": self.kind,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("blackboard event needs a tick"))?;
        let key = value.get("key").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("blackboard event needs a key"))?;
        if key.trim().is_empty() {
            return Err(KeystoneError::invalid("blackboard event key must be non-blank"));
        }
        let event_value = value.get("value").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("blackboard event needs a value"))?;
        if !event_value.is_finite() {
            return Err(KeystoneError::invalid("blackboard event value must be finite"));
        }
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("blackboard event needs a kind"))?;
        if kind.trim().is_empty() {
            return Err(KeystoneError::invalid("blackboard event kind must be non-blank"));
        }
        Ok(Self { tick, key: key.to_string(), value: event_value, kind: kind.to_string() })
    }
}

/// Fixed-step owner of the bounded facts and event history.
pub struct BlackboardRuntime {
    settings: BlackboardSettings,
    values: BTreeMap<String, BlackboardEntry>,
    events: Vec<BlackboardEvent>,
    tick: u64,
}

impl BlackboardRuntime {
    pub fn new(settings: BlackboardSettings) -> Self {
        Self { settings, values: BTreeMap::new(), events: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &BlackboardSettings { &self.settings }
    pub fn values(&self) -> &BTreeMap<String, BlackboardEntry> { &self.values }
    pub fn events(&self) -> &[BlackboardEvent] { &self.events }

    fn push_event(&mut self, key: String, value: f64, kind: &str) {
        if self.events.len() >= self.settings.max_history {
            self.events.remove(0);
        }
        self.events.push(BlackboardEvent {
            tick: self.tick, key, value, kind: kind.to_string(),
        });
    }

    /// Store a finite fact for ttl_ticks ticks and record a write event.
    /// An existing key is refreshed in place; a new key needs free capacity.
    pub fn write(&mut self, key: String, value: f64, ttl_ticks: u64) -> Result<()> {
        if key.trim().is_empty() {
            return Err(KeystoneError::invalid("blackboard key must be non-blank"));
        }
        if !value.is_finite() {
            return Err(KeystoneError::invalid("blackboard value must be finite"));
        }
        if !self.values.contains_key(&key) && self.values.len() >= self.settings.max_entries {
            return Err(KeystoneError::state("blackboard is at max_entries capacity"));
        }
        self.values.insert(key.clone(), BlackboardEntry {
            key: key.clone(),
            value,
            valid_after_tick: self.tick.saturating_add(ttl_ticks),
        });
        self.push_event(key, value, "write");
        Ok(())
    }

    /// Read a fact only while the current tick is before its expiry tick.
    pub fn read(&self, key: &str) -> Result<Option<f64>> {
        Ok(self.values.get(key)
            .filter(|entry| self.tick < entry.valid_after_tick)
            .map(|entry| entry.value))
    }

    /// Remove a fact and record a forget event; false if it was absent.
    pub fn forget(&mut self, key: &str) -> Result<bool> {
        if key.trim().is_empty() {
            return Err(KeystoneError::invalid("blackboard key must be non-blank"));
        }
        let Some(entry) = self.values.remove(key) else { return Ok(false); };
        self.push_event(entry.key, entry.value, "forget");
        Ok(true)
    }

    /// Close a tick: expire due facts in key order, then advance the tick.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("blackboard step must be positive and finite"));
        }
        let due: Vec<String> = self.values.iter()
            .filter(|(_, entry)| entry.valid_after_tick <= self.tick)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due {
            if let Some(entry) = self.values.remove(&key) {
                self.push_event(entry.key, entry.value, "expire");
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    /// Compact view: expired counts the retained expire events.
    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "entries": self.values.len(),
            "events": self.events.len(),
            "expired": self.events.iter().filter(|event| event.kind == "expire").count(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "values": self.values.values().map(BlackboardEntry::to_json).collect::<Vec<_>>(),
            "events": self.events.iter().map(BlackboardEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("blackboard state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported blackboard schema: {schema}")));
        }
        let settings = BlackboardSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("blackboard state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("blackboard state needs a tick"))?;
        let items = value.get("values").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("blackboard values must be an array"))?;
        if items.len() > runtime.settings.max_entries {
            return Err(KeystoneError::invalid("blackboard entries exceed capacity"));
        }
        for item in items {
            let entry = BlackboardEntry::from_json(item)?;
            if runtime.values.insert(entry.key.clone(), entry).is_some() {
                return Err(KeystoneError::invalid("blackboard snapshot has duplicate keys"));
            }
        }
        let events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("blackboard events must be an array"))?;
        if events.len() > runtime.settings.max_history {
            return Err(KeystoneError::invalid("blackboard event history exceeds capacity"));
        }
        for item in events {
            let event = BlackboardEvent::from_json(item)?;
            if event.tick > runtime.tick {
                return Err(KeystoneError::invalid("blackboard event is from a future tick"));
            }
            if !matches!(event.kind.as_str(), "write" | "forget" | "expire") {
                return Err(KeystoneError::invalid("blackboard event has an unknown kind"));
            }
            if !event.value.is_finite() {
                return Err(KeystoneError::invalid("blackboard event value must be finite"));
            }
            runtime.events.push(event);
        }
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(BlackboardSettings::new(0, 64).is_err());
        assert!(BlackboardSettings::new(32, 0).is_err());
        let settings = BlackboardSettings::new(32, 64).unwrap();
        assert_eq!(settings.report()["max_entries"], 32);
        assert_eq!(settings.report()["max_history"], 64);
        assert_eq!(BlackboardSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn ttl_expires() {
        let mut runtime = BlackboardRuntime::new(BlackboardSettings::new(8, 8).unwrap());
        assert!(runtime.write("target".to_string(), 3.0, 1).is_ok());
        assert_eq!(runtime.read("target").unwrap(), Some(3.0));
        runtime.step(1.0 / 60.0).unwrap();
        assert_eq!(runtime.read("target").unwrap(), None);
        assert_eq!(runtime.values().len(), 1);
        runtime.step(1.0 / 60.0).unwrap();
        assert!(runtime.values().is_empty());
        assert_eq!(runtime.events().last().unwrap().kind, "expire");
        assert_eq!(runtime.report()["expired"], 1);
        assert!(runtime.step(0.0).is_err());
    }
}
