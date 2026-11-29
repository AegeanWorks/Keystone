//! Deterministic achievement tracker (CPU-only).
//!
//! Achievements are keyed by string id in a BTreeMap, counters are updated
//! synchronously and unlock events are appended in id order at the tick of the
//! record that crossed the threshold. The same record stream therefore replays
//! identically on every run. The module is pure in-memory state and has no GPU
//! path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// Validated capacity of an achievement runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementSettings {
    pub max_definitions: usize,
    pub max_unlocks: usize,
}

impl AchievementSettings {
    pub fn new(max_definitions: usize, max_unlocks: usize) -> Result<Self> {
        if max_definitions == 0 || max_unlocks == 0 {
            return Err(KeystoneError::invalid(
                "achievements need positive max_definitions and max_unlocks"));
        }
        Ok(Self { max_definitions, max_unlocks })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_definitions": self.max_definitions,
            "max_unlocks": self.max_unlocks,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("achievement settings need integer {key}")));
        let bounded = |key: &str| {
            usize::try_from(integer(key)?)
                .map_err(|_| KeystoneError::invalid(
                    format!("achievement settings {key} is out of range")))
        };
        Self::new(bounded("max_definitions")?, bounded("max_unlocks")?)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_definitions": self.max_definitions,
            "max_unlocks": self.max_unlocks,
        })
    }
}

/// One achievement definition. The counter name selects which counter drives
/// the unlock: the achievement fires when that counter reaches its threshold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementDefinition {
    pub id: String,
    pub counter: String,
    pub threshold: u64,
    pub name: String,
}

impl AchievementDefinition {
    fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            return Err(KeystoneError::invalid("achievement id must be non-blank"));
        }
        if self.counter.trim().is_empty() {
            return Err(KeystoneError::invalid("achievement counter must be non-blank"));
        }
        if self.name.trim().is_empty() {
            return Err(KeystoneError::invalid("achievement name must be non-blank"));
        }
        if self.threshold == 0 {
            return Err(KeystoneError::invalid("achievement threshold must be positive"));
        }
        Ok(())
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "counter": self.counter,
            "threshold": self.threshold,
            "name": self.name,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let text = |key: &str| -> Result<String> { Ok(value.get(key).and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid(
                format!("achievement definition needs a string {key}")))?
            .to_string()) };
        let definition = Self {
            id: text("id")?,
            counter: text("counter")?,
            threshold: value.get("threshold").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid(
                    "achievement definition needs an integer threshold"))?,
            name: text("name")?,
        };
        definition.validate()?;
        Ok(definition)
    }
}

/// One deterministic unlock, recorded at the tick of the crossing record.
#[derive(Debug, Clone, PartialEq)]
pub struct UnlockEvent {
    pub tick: u64,
    pub id: String,
    pub counter: String,
    pub value: u64,
}

impl UnlockEvent {
    fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "id": self.id,
            "counter": self.counter,
            "value": self.value,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("achievement unlock needs integer {key}")));
        let text = |key: &str| -> Result<String> { Ok(value.get(key).and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid(
                format!("achievement unlock needs a string {key}")))?
            .to_string()) };
        Ok(Self {
            tick: integer("tick")?,
            id: text("id")?,
            counter: text("counter")?,
            value: integer("value")?,
        })
    }
}

/// Fixed-order achievement runtime with replayable counters and unlocks.
#[derive(Debug, Clone, PartialEq)]
pub struct AchievementRuntime {
    settings: AchievementSettings,
    definitions: BTreeMap<String, AchievementDefinition>,
    counters: BTreeMap<String, u64>,
    unlocks: Vec<UnlockEvent>,
    tick: u64,
}

impl AchievementRuntime {
    pub fn new(settings: AchievementSettings) -> Self {
        Self {
            settings,
            definitions: BTreeMap::new(),
            counters: BTreeMap::new(),
            unlocks: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &AchievementSettings { &self.settings }
    pub fn definitions(&self) -> &BTreeMap<String, AchievementDefinition> { &self.definitions }
    pub fn counters(&self) -> &BTreeMap<String, u64> { &self.counters }
    pub fn unlocks(&self) -> &[UnlockEvent] { &self.unlocks }

    /// Register a definition. Blank fields, zero thresholds, duplicate ids and
    /// definitions beyond capacity are rejected without touching state.
    pub fn define(&mut self, def: AchievementDefinition) -> Result<()> {
        def.validate()?;
        if self.definitions.contains_key(&def.id) {
            return Err(KeystoneError::invalid(
                format!("achievement {} already exists", def.id)));
        }
        if self.definitions.len() >= self.settings.max_definitions {
            return Err(KeystoneError::state("achievement definition capacity reached"));
        }
        self.definitions.insert(def.id.clone(), def);
        Ok(())
    }

    /// Add to a counter and unlock every matching achievement whose threshold
    /// is now met and which has not already been recorded. Unlock events are
    /// emitted in definition id order and the unlock log is capped FIFO.
    pub fn record(&mut self, counter: &str, amount: u64) -> Result<()> {
        if counter.trim().is_empty() {
            return Err(KeystoneError::invalid("achievement counter must be non-blank"));
        }
        if amount == 0 {
            return Err(KeystoneError::invalid("achievement record amount must be positive"));
        }
        let value = self.counters.get(counter).copied().unwrap_or(0)
            .checked_add(amount)
            .ok_or_else(|| KeystoneError::invalid("achievement counter overflow"))?;
        self.counters.insert(counter.to_string(), value);
        let tick = self.tick;
        let pending = self.definitions.values()
            .filter(|def| def.counter == counter && value >= def.threshold)
            .filter(|def| !self.unlocks.iter().any(|event| event.id == def.id))
            .map(|def| UnlockEvent {
                tick,
                id: def.id.clone(),
                counter: def.counter.clone(),
                value,
            })
            .collect::<Vec<_>>();
        for event in pending {
            if self.unlocks.len() >= self.settings.max_unlocks {
                self.unlocks.remove(0);
            }
            self.unlocks.push(event);
        }
        Ok(())
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid(
                "achievement step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "definitions": self.definitions.len(),
            "counters": self.counters.len(),
            "unlocks": self.unlocks.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "definitions": self.definitions.values()
                .map(AchievementDefinition::to_json).collect::<Vec<_>>(),
            "counters": self.counters,
            "unlocks": self.unlocks.iter().map(UnlockEvent::to_json)
                .collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (definition order, unlocks and tick intact).
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("achievement snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported achievement snapshot schema"));
        }
        let settings = AchievementSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid(
                    "achievement snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);
        for entry in value.get("definitions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid(
                "achievement snapshot needs definitions"))? {
            let def = AchievementDefinition::from_json(entry)?;
            if runtime.definitions.contains_key(&def.id) {
                return Err(KeystoneError::invalid(
                    "duplicate achievement definition in snapshot"));
            }
            runtime.definitions.insert(def.id.clone(), def);
        }
        if runtime.definitions.len() > runtime.settings.max_definitions {
            return Err(KeystoneError::invalid(
                "achievement snapshot exceeds max_definitions"));
        }
        runtime.counters = value.get("counters").and_then(Value::as_object)
            .ok_or_else(|| KeystoneError::invalid(
                "achievement snapshot needs counters"))?
            .iter()
            .map(|(name, amount)| {
                let amount = amount.as_u64()
                    .ok_or_else(|| KeystoneError::invalid(
                        "achievement counter value must be an integer"))?;
                if name.trim().is_empty() {
                    return Err(KeystoneError::invalid(
                        "achievement counter name must be non-blank"));
                }
                Ok((name.clone(), amount))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        runtime.unlocks = value.get("unlocks").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid(
                "achievement snapshot needs unlocks"))?
            .iter().map(UnlockEvent::from_json).collect::<Result<Vec<_>>>()?;
        if runtime.unlocks.len() > runtime.settings.max_unlocks {
            return Err(KeystoneError::invalid("achievement snapshot exceeds max_unlocks"));
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("achievement snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(AchievementSettings::new(0, 64).is_err());
        assert!(AchievementSettings::new(32, 0).is_err());
        let settings = AchievementSettings::new(32, 64).unwrap();
        assert_eq!(AchievementSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_definitions"], 32);
        assert_eq!(settings.report()["max_unlocks"], 64);
    }

    #[test]
    fn unlock_fires_once() {
        let mut runtime = AchievementRuntime::new(AchievementSettings::new(4, 4).unwrap());
        let def = AchievementDefinition {
            id: "first-blood".to_string(),
            counter: "kills".to_string(),
            threshold: 3,
            name: "First Blood".to_string(),
        };
        runtime.define(def).unwrap();
        assert!(runtime.define(AchievementDefinition {
            id: "first-blood".to_string(),
            counter: "kills".to_string(),
            threshold: 3,
            name: "First Blood".to_string(),
        }).is_err());
        runtime.record("kills", 2).unwrap();
        assert!(runtime.unlocks().is_empty());
        runtime.record("kills", 1).unwrap();
        assert_eq!(runtime.unlocks().len(), 1);
        assert_eq!(runtime.unlocks()[0].id, "first-blood");
        assert_eq!(runtime.unlocks()[0].tick, 0);
        runtime.record("kills", 5).unwrap();
        assert_eq!(runtime.unlocks().len(), 1);
        assert_eq!(runtime.counters()["kills"], 8);
    }
}
