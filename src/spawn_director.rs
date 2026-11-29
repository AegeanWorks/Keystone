//! Deterministic spawn director with replayable, bounded spawn events.
//!
//! Settings, rules and runtime state are plain JSON values, so the same seed
//! replays the same event stream across runs. Every mutation validates before
//! it touches state. The module is pure in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One weighted, interval-gated spawn rule.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnRule {
    pub id: u32,
    pub prefab: String,
    pub weight: u32,
    pub interval_ticks: u64,
    pub max_alive: u32,
}

impl SpawnRule {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "prefab": self.prefab, "weight": self.weight,
            "interval_ticks": self.interval_ticks, "max_alive": self.max_alive,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("spawn rule needs a valid id"))? as u32;
        let prefab = value.get("prefab").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("spawn rule needs a prefab"))?
            .to_string();
        let weight = value.get("weight").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("spawn rule needs a valid weight"))? as u32;
        let interval_ticks = value.get("interval_ticks").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("spawn rule needs an interval"))?;
        let max_alive = value.get("max_alive").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("spawn rule needs a valid max_alive"))? as u32;
        Ok(Self { id, prefab, weight, interval_ticks, max_alive })
    }
}

/// Validated director configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnSettings {
    pub seed: u64,
    pub max_spawns_per_tick: usize,
    pub capacity: usize,
}

impl SpawnSettings {
    pub fn new(seed: u64, max_spawns_per_tick: usize, capacity: usize) -> Result<Self> {
        if max_spawns_per_tick == 0 || capacity == 0 {
            return Err(KeystoneError::invalid(
                "spawn settings need a positive max_spawns_per_tick and capacity"));
        }
        Ok(Self { seed, max_spawns_per_tick, capacity })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "seed": self.seed,
            "max_spawns_per_tick": self.max_spawns_per_tick,
            "capacity": self.capacity,
            "rules": [],
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
            value.get("max_spawns_per_tick").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("capacity").and_then(Value::as_u64).unwrap_or(0) as usize,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "seed": self.seed,
            "capacity": self.capacity,
            "max_spawns_per_tick": self.max_spawns_per_tick,
            "rules": [],
        })
    }
}

/// One emitted spawn, recorded for replay and inspection.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnEvent {
    pub tick: u64,
    pub rule_id: u32,
    pub prefab: String,
}

impl SpawnEvent {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "rule_id": self.rule_id, "prefab": self.prefab})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("spawn event needs a tick"))?;
        let rule_id = value.get("rule_id").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("spawn event needs a rule_id"))? as u32;
        let prefab = value.get("prefab").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("spawn event needs a prefab"))?
            .to_string();
        Ok(Self { tick, rule_id, prefab })
    }
}

/// Deterministic rule director with bounded event history.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnRuntime {
    settings: SpawnSettings,
    rules: Vec<SpawnRule>,
    state: u64,
    alive: BTreeMap<u32, u32>,
    events: Vec<SpawnEvent>,
    tick: u64,
}

impl SpawnRuntime {
    pub fn new(settings: SpawnSettings) -> Self {
        let state = settings.seed;
        Self {
            settings,
            rules: Vec::new(),
            state,
            alive: BTreeMap::new(),
            events: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &SpawnSettings { &self.settings }
    pub fn rules(&self) -> &[SpawnRule] { &self.rules }
    pub fn events(&self) -> &[SpawnEvent] { &self.events }
    pub fn alive(&self) -> &BTreeMap<u32, u32> { &self.alive }

    /// Add a validated rule, keeping the rule list in ascending id order.
    pub fn add_rule(&mut self, rule: SpawnRule) -> Result<()> {
        if rule.prefab.trim().is_empty() {
            return Err(KeystoneError::invalid("spawn rule prefab must be non-blank"));
        }
        if rule.weight == 0 || rule.interval_ticks == 0 {
            return Err(KeystoneError::invalid(
                "spawn rule needs a non-zero weight and interval_ticks"));
        }
        if self.rules.iter().any(|existing| existing.id == rule.id) {
            return Err(KeystoneError::invalid(
                format!("duplicate spawn rule id {}", rule.id)));
        }
        let position = self.rules.iter().position(|existing| existing.id > rule.id)
            .unwrap_or(self.rules.len());
        self.rules.insert(position, rule);
        Ok(())
    }

    /// Advance one LCG step and return the raw state word.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.state
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self) -> Result<Value> {
        self.tick += 1;
        let rules = self.rules.clone();
        let mut spawned = 0usize;
        for rule in &rules {
            if spawned >= self.settings.max_spawns_per_tick
                || self.events.len() >= self.settings.capacity {
                break;
            }
            if self.tick % rule.interval_ticks != 0 {
                continue;
            }
            let current = self.alive.get(&rule.id).copied().unwrap_or(0);
            if current >= rule.max_alive {
                continue;
            }
            let roll = self.next();
            if roll % rule.weight as u64 != 0 {
                continue;
            }
            *self.alive.entry(rule.id).or_insert(0) += 1;
            self.events.push(SpawnEvent {
                tick: self.tick,
                rule_id: rule.id,
                prefab: rule.prefab.clone(),
            });
            spawned += 1;
        }
        Ok(self.report())
    }

    /// Retire one alive instance of a rule, reporting whether one existed.
    pub fn despawn(&mut self, rule_id: u32) -> Result<bool> {
        let remaining = self.alive.get(&rule_id).copied().unwrap_or(0);
        if remaining == 0 {
            return Ok(false);
        }
        if remaining == 1 {
            self.alive.remove(&rule_id);
        } else {
            self.alive.insert(rule_id, remaining - 1);
        }
        Ok(true)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "rules": self.rules.len(),
            "alive": self.alive.values().sum::<u32>(),
            "events": self.events.len(),
            "capacity": self.settings.capacity,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "rules": self.rules.iter().map(SpawnRule::to_json).collect::<Vec<_>>(),
            "state": self.state,
            "alive": self.alive,
            "events": self.events.iter().map(SpawnEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (state, rules, alive counts, events and tick).
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("spawn snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported spawn snapshot schema"));
        }
        let settings = SpawnSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("spawn snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let rules = value.get("rules").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("spawn rules must be an array"))?;
        for entry in rules {
            runtime.add_rule(SpawnRule::from_json(entry)?)?;
        }

        runtime.state = value.get("state").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("spawn snapshot needs state"))?;

        if let Some(map) = value.get("alive").and_then(Value::as_object) {
            for (key, count) in map {
                let id = key.parse::<u32>().map_err(|_|
                    KeystoneError::invalid("spawn alive key must be an integer"))?;
                let alive = count.as_u64()
                    .filter(|n| *n <= u32::MAX as u64)
                    .ok_or_else(|| KeystoneError::invalid("spawn alive count is invalid"))? as u32;
                runtime.alive.insert(id, alive);
            }
        }

        if let Some(events) = value.get("events").and_then(Value::as_array) {
            runtime.events = events.iter().map(SpawnEvent::from_json)
                .collect::<Result<Vec<_>>>()?;
        }

        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("spawn snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(SpawnSettings::new(1, 1, 0).is_err());
        assert!(SpawnSettings::new(1, 0, 1).is_err());
        assert!(SpawnSettings::new(1, 1, 1).is_ok());
    }

    #[test]
    fn lcg_is_deterministic() {
        let mut first = SpawnRuntime::new(SpawnSettings::new(7, 1, 8).unwrap());
        let mut replay = SpawnRuntime::new(SpawnSettings::new(7, 1, 8).unwrap());
        let mut other = SpawnRuntime::new(SpawnSettings::new(8, 1, 8).unwrap());
        let a = (0..16).map(|_| first.next()).collect::<Vec<_>>();
        let b = (0..16).map(|_| replay.next()).collect::<Vec<_>>();
        let c = (0..16).map(|_| other.next()).collect::<Vec<_>>();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
