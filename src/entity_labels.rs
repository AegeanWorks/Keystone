//! Deterministic entity label registry (CPU-only).
//!
//! Labels are keyed by entity id and label key in nested BTreeMaps, so
//! queries return entity ids in ascending order and snapshots replay byte for
//! byte. Every mutation emits a replayable event at the current tick. The
//! module is pure in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One stored label, used as the stable wire form of the registry.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub entity: u64,
    pub key: String,
    pub value: String,
}

impl Label {
    fn to_json(&self) -> Value {
        json!({
            "entity": self.entity,
            "key": self.key,
            "value": self.value,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let entity = value.get("entity").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("entity label needs an integer entity"))?;
        let read = |key: &str| value.get(key).and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| KeystoneError::invalid(
                format!("entity label needs a string {key}")));
        let key = read("key")?;
        let label_value = read("value")?;
        if key.trim().is_empty() || label_value.trim().is_empty() {
            return Err(KeystoneError::invalid("entity label key and value must be non-blank"));
        }
        Ok(Self { entity, key, value: label_value })
    }
}

/// Validated capacities of an entity label registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelSettings {
    pub max_entities: usize,
    pub max_labels: usize,
}

impl LabelSettings {
    pub fn new(max_entities: usize, max_labels: usize) -> Result<Self> {
        if max_entities == 0 || max_labels == 0 {
            return Err(KeystoneError::invalid(
                "entity labels need positive max_entities and max_labels"));
        }
        Ok(Self { max_entities, max_labels })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_entities": self.max_entities,
            "max_labels": self.max_labels,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let read = |key: &str| value.get(key).and_then(Value::as_u64)
            .and_then(|raw| usize::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid(
                format!("label settings need a positive integer {key}")));
        Self::new(read("max_entities")?, read("max_labels")?)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_entities": self.max_entities,
            "max_labels": self.max_labels,
        })
    }
}

/// One deterministic label mutation, recorded at the tick it happened.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelEvent {
    pub tick: u64,
    pub entity: u64,
    pub key: String,
    pub kind: String,
}

impl LabelEvent {
    fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "entity": self.entity,
            "key": self.key,
            "kind": self.kind,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("label event needs an integer {key}")));
        let read = |key: &str| value.get(key).and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| KeystoneError::invalid(
                format!("label event needs a string {key}")));
        let key = read("key")?;
        let kind = read("kind")?;
        if key.trim().is_empty() || kind.trim().is_empty() {
            return Err(KeystoneError::invalid("label event key and kind must be non-blank"));
        }
        Ok(Self {
            tick: integer("tick")?,
            entity: integer("entity")?,
            key,
            kind,
        })
    }
}

/// Bounded, replayable registry of labels attached to entity ids.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelRuntime {
    settings: LabelSettings,
    labels: BTreeMap<u64, BTreeMap<String, String>>,
    events: Vec<LabelEvent>,
    tick: u64,
}

impl LabelRuntime {
    pub fn new(settings: LabelSettings) -> Self {
        Self {
            settings,
            labels: BTreeMap::new(),
            events: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &LabelSettings { &self.settings }
    pub fn labels(&self) -> &BTreeMap<u64, BTreeMap<String, String>> { &self.labels }
    pub fn events(&self) -> &[LabelEvent] { &self.events }

    fn label_count(&self) -> usize {
        self.labels.values().map(BTreeMap::len).sum()
    }

    /// Store a label. Blank keys/values and capacity overruns are rejected
    /// before any state is touched; a new key appends a 'set' event.
    pub fn set(&mut self, entity: u64, key: String, value: String) -> Result<()> {
        if key.trim().is_empty() || value.trim().is_empty() {
            return Err(KeystoneError::invalid("entity label key and value must be non-blank"));
        }
        let new_entity = !self.labels.contains_key(&entity);
        if new_entity && self.labels.len() >= self.settings.max_entities {
            return Err(KeystoneError::state("entity capacity reached"));
        }
        let new_key = new_entity
            || !self.labels.get(&entity).unwrap().contains_key(&key);
        if new_key && self.label_count() >= self.settings.max_labels {
            return Err(KeystoneError::state("label capacity reached"));
        }
        self.labels.entry(entity).or_default().insert(key.clone(), value);
        self.events.push(LabelEvent {
            tick: self.tick,
            entity,
            key,
            kind: "set".to_string(),
        });
        if self.events.len() > 256 { self.events.remove(0); }
        Ok(())
    }

    /// Read one label, if present.
    pub fn get(&self, entity: u64, key: &str) -> Result<Option<String>> {
        Ok(self.labels.get(&entity).and_then(|entry| entry.get(key)).cloned())
    }

    /// Remove one label, appending a 'removed' event and pruning an empty
    /// entity entry. Returns whether anything was removed.
    pub fn remove(&mut self, entity: u64, key: &str) -> Result<bool> {
        let removed = self.labels.get_mut(&entity)
            .map_or(false, |entry| entry.remove(key).is_some());
        if !removed {
            return Ok(false);
        }
        if self.labels.get(&entity).map_or(false, BTreeMap::is_empty) {
            self.labels.remove(&entity);
        }
        self.events.push(LabelEvent {
            tick: self.tick,
            entity,
            key: key.to_string(),
            kind: "removed".to_string(),
        });
        if self.events.len() > 256 { self.events.remove(0); }
        Ok(true)
    }

    /// All entities carrying exactly key = value, in ascending id order.
    pub fn query(&self, key: &str, value: &str) -> Result<Vec<u64>> {
        Ok(self.labels.iter()
            .filter(|(_, entry)| entry.get(key).map(String::as_str) == Some(value))
            .map(|(entity, _)| *entity)
            .collect())
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid(
                "entity label step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "entities": self.labels.len(),
            "labels": self.label_count(),
            "events": self.events.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        let labels = self.labels.iter()
            .flat_map(|(entity, entry)| {
                entry.iter().map(move |(key, value)| Label {
                    entity: *entity,
                    key: key.clone(),
                    value: value.clone(),
                })
            })
            .collect::<Vec<_>>();
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "labels": labels.iter().map(Label::to_json).collect::<Vec<_>>(),
            "events": self.events.iter().map(LabelEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (labels, event log and tick intact).
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("entity label snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported entity label snapshot schema"));
        }
        let settings = LabelSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid(
                    "entity label snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);
        for raw in value.get("labels").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("entity label snapshot needs labels"))? {
            let label = Label::from_json(raw)?;
            let new_key = runtime.labels.get(&label.entity)
                .map_or(true, |entry| !entry.contains_key(&label.key));
            if !new_key {
                return Err(KeystoneError::invalid("duplicate entity label in snapshot"));
            }
            if new_entity_cap(&runtime, label.entity) {
                return Err(KeystoneError::state("entity capacity reached"));
            }
            if runtime.label_count() >= runtime.settings.max_labels {
                return Err(KeystoneError::state("label capacity reached"));
            }
            runtime.labels.entry(label.entity).or_default()
                .insert(label.key, label.value);
        }
        runtime.events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("entity label snapshot needs events"))?
            .iter().map(LabelEvent::from_json).collect::<Result<Vec<_>>>()?;
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("entity label snapshot needs a tick"))?;
        Ok(runtime)
    }
}

fn new_entity_cap(runtime: &LabelRuntime, entity: u64) -> bool {
    !runtime.labels.contains_key(&entity)
        && runtime.labels.len() >= runtime.settings.max_entities
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(LabelSettings::new(0, 8).is_err());
        assert!(LabelSettings::new(8, 0).is_err());
        let settings = LabelSettings::new(8, 16).unwrap();
        assert_eq!(LabelSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_entities"], 8);
        assert_eq!(settings.report()["max_labels"], 16);
    }

    #[test]
    fn query_returns_sorted_entities() {
        let mut runtime = LabelRuntime::new(LabelSettings::new(8, 16).unwrap());
        runtime.set(9, "kind".to_string(), "boss".to_string()).unwrap();
        runtime.set(2, "kind".to_string(), "boss".to_string()).unwrap();
        runtime.set(5, "kind".to_string(), "boss".to_string()).unwrap();
        runtime.set(3, "kind".to_string(), "minion".to_string()).unwrap();
        assert_eq!(runtime.query("kind", "boss").unwrap(), vec![2, 5, 9]);
        assert_eq!(runtime.get(9, "kind").unwrap().as_deref(), Some("boss"));
        assert!(runtime.remove(9, "kind").unwrap());
        assert!(!runtime.labels().contains_key(&9));
        assert_eq!(runtime.query("kind", "boss").unwrap(), vec![2, 5]);
    }
}
