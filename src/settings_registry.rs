//! Deterministic, CPU-only project settings registry with capped replayable events.
//!
//! Pure state: a bounded collection of keyed settings, a FIFO event history and
//! a fixed-step tick. Two runtimes fed the same operations always report and
//! serialize identically. No editor surface or GPU work is involved.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One keyed project setting.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub key: String,
    pub value: String,
    pub category: String,
}

impl Setting {
    pub fn to_json(&self) -> Value {
        json!({"key": self.key, "value": self.value, "category": self.category})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let key = value.get("key").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("setting needs a key"))?
            .to_string();
        let val = value.get("value").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("setting needs a value"))?
            .to_string();
        let category = value.get("category").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("setting needs a category"))?
            .to_string();
        Ok(Self { key, value: val, category })
    }
}

/// Validated capacity bounds for a settings registry.
#[derive(Debug, Clone, PartialEq)]
pub struct RegistrySettings {
    pub max_settings: usize,
    pub max_history: usize,
}

fn positive_usize(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("registry settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("registry {key} is too large")))
}

impl RegistrySettings {
    pub fn new(max_settings: usize, max_history: usize) -> Result<Self> {
        if max_settings == 0 || max_history == 0 {
            return Err(KeystoneError::invalid("registry capacities must be positive"));
        }
        Ok(Self { max_settings, max_history })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_settings": self.max_settings, "max_history": self.max_history})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            positive_usize(value, "max_settings")?,
            positive_usize(value, "max_history")?,
        )
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable record in the retained settings event stream.
#[derive(Debug, Clone, PartialEq)]
pub struct RegistryEvent {
    pub tick: u64,
    pub key: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

impl RegistryEvent {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "key": self.key, "old": self.old, "new": self.new})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("registry event needs a tick"))?;
        let key = value.get("key").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("registry event needs a key"))?
            .to_string();
        let old = value.get("old").and_then(Value::as_str).map(str::to_string);
        let new = value.get("new").and_then(Value::as_str).map(str::to_string);
        Ok(Self { tick, key, old, new })
    }
}

/// Fixed-step owner of the settings registry and its event history.
/// Iteration follows BTreeMap key order; history evicts oldest events first.
pub struct RegistryRuntime {
    settings: RegistrySettings,
    values: BTreeMap<String, Setting>,
    events: Vec<RegistryEvent>,
    tick: u64,
}

impl RegistryRuntime {
    pub fn new(settings: RegistrySettings) -> Self {
        Self { settings, values: BTreeMap::new(), events: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &RegistrySettings { &self.settings }
    pub fn values(&self) -> &BTreeMap<String, Setting> { &self.values }
    pub fn events(&self) -> &[RegistryEvent] { &self.events }

    fn push_event(&mut self, key: &str, old: Option<String>, new: Option<String>) {
        if self.events.len() >= self.settings.max_history {
            self.events.remove(0);
        }
        self.events.push(RegistryEvent { tick: self.tick, key: key.to_string(), old, new });
    }

    /// Set a key. Rejects blank fields and new keys beyond capacity.
    pub fn set(&mut self, key: String, value: String, category: String) -> Result<()> {
        if key.trim().is_empty() {
            return Err(KeystoneError::invalid("registry key must be non-blank"));
        }
        if value.trim().is_empty() {
            return Err(KeystoneError::invalid("registry value must be non-blank"));
        }
        if category.trim().is_empty() {
            return Err(KeystoneError::invalid("registry category must be non-blank"));
        }
        let old = self.values.get(&key).map(|setting| setting.value.clone());
        if old.is_none() && self.values.len() >= self.settings.max_settings {
            return Err(KeystoneError::invalid("registry setting capacity reached"));
        }
        self.push_event(&key, old, Some(value.clone()));
        self.values.insert(key.clone(), Setting { key, value, category });
        Ok(())
    }

    /// Return the stored value for a key, or None when the key is absent.
    pub fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.values.get(key).map(|setting| setting.value.clone()))
    }

    /// Remove a key and record its event. Returns the old value if present.
    pub fn unset(&mut self, key: &str) -> Result<Option<String>> {
        let Some(setting) = self.values.remove(key) else {
            return Ok(None);
        };
        self.push_event(key, Some(setting.value.clone()), None);
        Ok(Some(setting.value))
    }

    /// Advance one deterministic tick.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("registry step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        let categories = self.values.values()
            .map(|setting| setting.category.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        json!({
            "schema": 1,
            "tick": self.tick,
            "settings": self.values.len(),
            "events": self.events.len(),
            "categories": categories,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "values": self.values.values().map(Setting::to_json).collect::<Vec<_>>(),
            "events": self.events.iter().map(RegistryEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("registry state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported registry schema: {schema}")));
        }
        let settings = RegistrySettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("registry state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("values").and_then(Value::as_array) {
            for entry in entries {
                let setting = Setting::from_json(entry)?;
                if runtime.values.len() >= runtime.settings.max_settings {
                    return Err(KeystoneError::invalid("registry values exceed capacity"));
                }
                runtime.values.insert(setting.key.clone(), setting);
            }
        }
        if let Some(entries) = value.get("events").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_history {
                return Err(KeystoneError::invalid("registry event history exceeds capacity"));
            }
            for entry in entries {
                runtime.events.push(RegistryEvent::from_json(entry)?);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("registry state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(RegistrySettings::new(0, 4).is_err());
        assert!(RegistrySettings::new(4, 0).is_err());
        let settings = RegistrySettings::new(4, 4).unwrap();
        assert_eq!(RegistrySettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_settings"], 4);
        assert_eq!(settings.report()["max_history"], 4);
    }

    #[test]
    fn set_records_old_value() {
        let mut runtime = RegistryRuntime::new(RegistrySettings::new(4, 4).unwrap());
        runtime.set("quality".to_string(), "low".to_string(), "render".to_string()).unwrap();
        assert_eq!(runtime.events()[0].old, None);
        assert_eq!(runtime.events()[0].new.as_deref(), Some("low"));
        runtime.set("quality".to_string(), "high".to_string(), "render".to_string()).unwrap();
        assert_eq!(runtime.events()[1].old.as_deref(), Some("low"));
        assert_eq!(runtime.events()[1].new.as_deref(), Some("high"));
        assert_eq!(runtime.get("quality").unwrap().as_deref(), Some("high"));
    }
}
