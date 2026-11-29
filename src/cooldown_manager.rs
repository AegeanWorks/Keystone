//! Deterministic, CPU-only cooldown manager with capped replayable events.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Fixed capacities for registered abilities and retained events.
#[derive(Debug, Clone, PartialEq)]
pub struct CooldownSettings {
    pub max_abilities: usize,
    pub max_events: usize,
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("cooldown settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("cooldown {key} is too large")))
}

impl CooldownSettings {
    pub fn new(max_abilities: usize, max_events: usize) -> Result<Self> {
        if max_abilities == 0 || max_events == 0 {
            return Err(KeystoneError::invalid("cooldown capacities must be positive"));
        }
        Ok(Self { max_abilities, max_events })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_abilities": self.max_abilities, "max_events": self.max_events})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(usize_field(value, "max_abilities")?, usize_field(value, "max_events")?)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable record in the retained cooldown event stream.
#[derive(Debug, Clone, PartialEq)]
pub struct CooldownEvent {
    pub tick: u64,
    pub id: String,
    pub kind: String,
}

impl CooldownEvent {
    fn new(tick: u64, id: &str, kind: &str) -> Self {
        Self { tick, id: id.to_string(), kind: kind.to_string() }
    }

    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "id": self.id, "kind": self.kind})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("cooldown event needs a tick"))?;
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("cooldown event needs an id"))?;
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("cooldown event needs a kind"))?;
        Ok(Self::new(tick, id, kind))
    }
}

/// Fixed-step cooldown state. Iteration follows BTreeMap key order.
pub struct CooldownRuntime {
    settings: CooldownSettings,
    remaining: BTreeMap<String, f64>,
    durations: BTreeMap<String, f64>,
    events: Vec<CooldownEvent>,
    tick: u64,
}

impl CooldownRuntime {
    pub fn new(settings: CooldownSettings) -> Self {
        Self { settings, remaining: BTreeMap::new(), durations: BTreeMap::new(),
            events: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &CooldownSettings { &self.settings }

    pub fn remaining(&self) -> &BTreeMap<String, f64> { &self.remaining }

    pub fn events(&self) -> &[CooldownEvent] { &self.events }

    /// Register an ability initially ready, with a strictly positive duration.
    pub fn register(&mut self, id: String, duration: f64) -> Result<()> {
        if id.trim().is_empty() {
            return Err(KeystoneError::invalid("cooldown ability needs a non-blank id"));
        }
        if !duration.is_finite() || duration <= 0.0 {
            return Err(KeystoneError::invalid("cooldown duration must be positive and finite"));
        }
        if self.durations.contains_key(&id) {
            return Err(KeystoneError::invalid(format!("cooldown ability already registered: {id}")));
        }
        if self.durations.len() >= self.settings.max_abilities {
            return Err(KeystoneError::invalid("cooldown ability capacity reached"));
        }
        self.durations.insert(id.clone(), duration);
        self.remaining.insert(id, 0.0);
        Ok(())
    }

    pub fn ready(&self, id: &str) -> Result<bool> {
        let remaining = self.remaining.get(id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown cooldown ability: {id}")))?;
        Ok(*remaining <= 0.0)
    }

    /// Start a cooldown if ready; a triggered ability is not re-triggerable.
    pub fn trigger(&mut self, id: &str) -> Result<bool> {
        if !self.ready(id)? { return Ok(false); }
        let duration = self.durations.get(id).copied()
            .ok_or_else(|| KeystoneError::invalid(format!("unknown cooldown ability: {id}")))?;
        self.remaining.insert(id.to_string(), duration);
        self.push_event(id, "started");
        Ok(true)
    }

    fn push_event(&mut self, id: &str, kind: &str) {
        if self.events.len() >= self.settings.max_events {
            self.events.remove(0);
        }
        self.events.push(CooldownEvent::new(self.tick, id, kind));
    }

    /// Advance every registered cooldown by dt in sorted id order.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("cooldown step must be positive and finite"));
        }
        let ids: Vec<String> = self.remaining.keys().cloned().collect();
        for id in ids {
            let (previous, next) = {
                let remaining = self.remaining.get_mut(&id).expect("cooldown id from keys");
                let next = (*remaining - dt).max(0.0);
                let previous = *remaining;
                *remaining = next;
                (previous, next)
            };
            if previous > 0.0 && next <= 0.0 {
                self.push_event(&id, "ready");
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "abilities": self.durations.len(),
            "active": self.remaining.values().filter(|value| **value > 0.0).count(),
            "events": self.events.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "remaining": self.remaining,
            "durations": self.durations,
            "events": self.events.iter().map(CooldownEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("cooldown state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported cooldown schema: {schema}")));
        }
        let settings = CooldownSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("cooldown state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("remaining").and_then(Value::as_object) {
            for (id, entry) in entries {
                let remaining = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cooldown remaining must be numeric"))?;
                if !remaining.is_finite() || remaining < 0.0 {
                    return Err(KeystoneError::invalid("cooldown remaining must be finite and non-negative"));
                }
                runtime.remaining.insert(id.clone(), remaining);
            }
        }
        if let Some(entries) = value.get("durations").and_then(Value::as_object) {
            for (id, entry) in entries {
                let duration = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cooldown duration must be numeric"))?;
                if !duration.is_finite() || duration <= 0.0 {
                    return Err(KeystoneError::invalid("cooldown duration must be finite and positive"));
                }
                runtime.durations.insert(id.clone(), duration);
            }
        }
        if let Some(entries) = value.get("events").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_events {
                return Err(KeystoneError::invalid("cooldown event history exceeds capacity"));
            }
            for entry in entries {
                runtime.events.push(CooldownEvent::from_json(entry)?);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("cooldown state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(CooldownSettings::new(0, 4).is_err());
        assert!(CooldownSettings::new(4, 0).is_err());
        assert!(CooldownSettings::new(1, 1).is_ok());
    }

    #[test]
    fn trigger_requires_ready() {
        let mut runtime = CooldownRuntime::new(CooldownSettings::new(2, 4).unwrap());
        runtime.register("dash".to_string(), 1.0).unwrap();
        assert!(runtime.trigger("dash").unwrap());
        assert!(!runtime.trigger("dash").unwrap());
        assert!(runtime.trigger("missing").is_err());
        runtime.step(1.0).unwrap();
        assert!(runtime.trigger("dash").unwrap());
        assert_eq!(runtime.events().len(), 3);
    }
}
