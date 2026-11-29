//! Deterministic faction reputation (CPU-only).
//!
//! Factions are keyed by string name in a BTreeMap, reputation changes are
//! applied synchronously and clamped to a fixed range, and every change emits
//! a replayable event at the current tick. Tiers are derived only from clamped
//! values and validated thresholds, so the same change stream replays
//! identically on every run. The module is pure in-memory state and has no GPU
//! path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;
const VALUE_MIN: i64 = -1000;
const VALUE_MAX: i64 = 1000;

/// Standing of a faction, ordered from worst to best.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReputationTier {
    Hostile,
    Neutral,
    Friendly,
    Allied,
}

impl ReputationTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Hostile => "hostile",
            Self::Neutral => "neutral",
            Self::Friendly => "friendly",
            Self::Allied => "allied",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "hostile" => Ok(Self::Hostile),
            "neutral" => Ok(Self::Neutral),
            "friendly" => Ok(Self::Friendly),
            "allied" => Ok(Self::Allied),
            other => Err(KeystoneError::invalid(format!("unknown reputation tier: {other}"))),
        }
    }

    /// Stable ordering used to compare standings.
    pub fn rank(&self) -> u8 {
        match self {
            Self::Hostile => 0,
            Self::Neutral => 1,
            Self::Friendly => 2,
            Self::Allied => 3,
        }
    }
}

/// Validated capacities and tier thresholds of a reputation runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactionSettings {
    pub max_factions: usize,
    pub max_events: usize,
    pub friendly_at: i64,
    pub allied_at: i64,
}

impl FactionSettings {
    pub fn new(
        max_factions: usize,
        max_events: usize,
        friendly_at: i64,
        allied_at: i64,
    ) -> Result<Self> {
        if max_factions == 0 || max_events == 0 {
            return Err(KeystoneError::invalid(
                "reputation needs positive max_factions and max_events"));
        }
        if friendly_at <= 0 {
            return Err(KeystoneError::invalid("friendly_at must be positive"));
        }
        if allied_at <= friendly_at {
            return Err(KeystoneError::invalid("allied_at must exceed friendly_at"));
        }
        Ok(Self { max_factions, max_events, friendly_at, allied_at })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_factions": self.max_factions,
            "max_events": self.max_events,
            "friendly_at": self.friendly_at,
            "allied_at": self.allied_at,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_i64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("faction settings need integer {key}")));
        let bounded = |key: &str| {
            usize::try_from(integer(key)?)
                .map_err(|_| KeystoneError::invalid(
                    format!("faction settings {key} is out of range")))
        };
        Self::new(
            bounded("max_factions")?,
            bounded("max_events")?,
            integer("friendly_at")?,
            integer("allied_at")?,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "max_factions": self.max_factions,
            "friendly_at": self.friendly_at,
            "allied_at": self.allied_at,
        })
    }
}

/// One deterministic reputation change, recorded at the tick of the change.
#[derive(Debug, Clone, PartialEq)]
pub struct ReputationEvent {
    pub tick: u64,
    pub faction: String,
    pub delta: i64,
    pub tier: ReputationTier,
    pub value: i64,
}

impl ReputationEvent {
    fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "faction": self.faction,
            "delta": self.delta,
            "tier": self.tier.as_str(),
            "value": self.value,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_i64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("reputation event needs integer {key}")));
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("reputation event needs an integer tick"))?;
        let faction = value.get("faction").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid(
                "reputation event needs a string faction"))?
            .to_string();
        if faction.trim().is_empty() {
            return Err(KeystoneError::invalid("reputation event faction must be non-blank"));
        }
        let tier = value.get("tier").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("reputation event needs a string tier"))?;
        Ok(Self {
            tick,
            faction,
            delta: integer("delta")?,
            tier: ReputationTier::from_str(tier)?,
            value: integer("value")?,
        })
    }
}

/// Fixed-order reputation runtime with replayable values and change events.
#[derive(Debug, Clone, PartialEq)]
pub struct ReputationRuntime {
    settings: FactionSettings,
    values: BTreeMap<String, i64>,
    events: Vec<ReputationEvent>,
    tick: u64,
}

impl ReputationRuntime {
    pub fn new(settings: FactionSettings) -> Self {
        Self {
            settings,
            values: BTreeMap::new(),
            events: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &FactionSettings { &self.settings }
    pub fn values(&self) -> &BTreeMap<String, i64> { &self.values }
    pub fn events(&self) -> &[ReputationEvent] { &self.events }

    fn tier_for_value(&self, value: i64) -> ReputationTier {
        if value < 0 {
            ReputationTier::Hostile
        } else if value < self.settings.friendly_at {
            ReputationTier::Neutral
        } else if value < self.settings.allied_at {
            ReputationTier::Friendly
        } else {
            ReputationTier::Allied
        }
    }

    /// Register a faction at zero reputation. Blank names, duplicates and
    /// registrations beyond capacity are rejected without touching state.
    pub fn register(&mut self, faction: String) -> Result<()> {
        if faction.trim().is_empty() {
            return Err(KeystoneError::invalid("faction name must be non-blank"));
        }
        if self.values.contains_key(&faction) {
            return Err(KeystoneError::invalid(
                format!("faction {faction} already exists")));
        }
        if self.values.len() >= self.settings.max_factions {
            return Err(KeystoneError::state("faction capacity reached"));
        }
        self.values.insert(faction, 0);
        Ok(())
    }

    /// Classify a registered faction by its clamped reputation value.
    pub fn tier(&self, faction: &str) -> Result<ReputationTier> {
        let value = self.values.get(faction).copied()
            .ok_or_else(|| KeystoneError::invalid(format!("unknown faction: {faction}")))?;
        Ok(self.tier_for_value(value))
    }

    /// Apply a delta with checked addition, clamp to [-1000, 1000], append the
    /// resulting event (capped FIFO) and return a clone of that event.
    pub fn change(&mut self, faction: &str, delta: i64) -> Result<ReputationEvent> {
        let current = self.values.get(faction).copied()
            .ok_or_else(|| KeystoneError::invalid(format!("unknown faction: {faction}")))?;
        let value = current.checked_add(delta)
            .ok_or_else(|| KeystoneError::invalid("reputation overflow"))?
            .clamp(VALUE_MIN, VALUE_MAX);
        let event = ReputationEvent {
            tick: self.tick,
            faction: faction.to_string(),
            delta,
            tier: self.tier_for_value(value),
            value,
        };
        self.values.insert(faction.to_string(), value);
        if self.events.len() >= self.settings.max_events {
            self.events.remove(0);
        }
        self.events.push(event.clone());
        Ok(event)
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid(
                "reputation step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "factions": self.values.len(),
            "events": self.events.len(),
            "hostile": self.values.values().filter(|&&value| value < 0).count(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "values": self.values,
            "events": self.events.iter().map(ReputationEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (values, event log and tick intact).
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("reputation snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported reputation snapshot schema"));
        }
        let settings = FactionSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid(
                    "reputation snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);
        runtime.values = value.get("values").and_then(Value::as_object)
            .ok_or_else(|| KeystoneError::invalid("reputation snapshot needs values"))?
            .iter()
            .map(|(faction, value)| {
                let value = value.as_i64()
                    .ok_or_else(|| KeystoneError::invalid(
                        "reputation value must be an integer"))?;
                if faction.trim().is_empty() {
                    return Err(KeystoneError::invalid(
                        "reputation faction name must be non-blank"));
                }
                Ok((faction.clone(), value))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        if runtime.values.len() > runtime.settings.max_factions {
            return Err(KeystoneError::invalid("reputation snapshot exceeds max_factions"));
        }
        runtime.events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("reputation snapshot needs events"))?
            .iter().map(ReputationEvent::from_json).collect::<Result<Vec<_>>>()?;
        if runtime.events.len() > runtime.settings.max_events {
            return Err(KeystoneError::invalid("reputation snapshot exceeds max_events"));
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("reputation snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_thresholds() {
        assert!(FactionSettings::new(0, 64, 25, 75).is_err());
        assert!(FactionSettings::new(16, 0, 25, 75).is_err());
        assert!(FactionSettings::new(16, 64, 0, 75).is_err());
        assert!(FactionSettings::new(16, 64, 25, 25).is_err());
        assert!(FactionSettings::new(16, 64, 25, 10).is_err());
        let settings = FactionSettings::new(16, 64, 25, 75).unwrap();
        assert_eq!(FactionSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_factions"], 16);
        assert_eq!(settings.report()["friendly_at"], 25);
        assert_eq!(settings.report()["allied_at"], 75);
    }

    #[test]
    fn change_rejects_unknown_faction() {
        let mut runtime = ReputationRuntime::new(
            FactionSettings::new(16, 64, 25, 75).unwrap());
        assert!(runtime.change("ghost", 10).is_err());
        assert!(runtime.tier("ghost").is_err());
        assert!(runtime.values().is_empty());
        assert!(runtime.events().is_empty());
        runtime.register("guild".to_string()).unwrap();
        let event = runtime.change("guild", 10).unwrap();
        assert_eq!(event.tier, ReputationTier::Neutral);
        assert_eq!(runtime.tier("guild").unwrap(), ReputationTier::Neutral);
    }
}
