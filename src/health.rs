//! Deterministic per-entity health, shielding and damage runtime.
//!
//! Damage events are queued with an increasing sequence number and applied in
//! a fixed order during step, so the same event stream replays identically on
//! every run. Entities are keyed by plain u64 ids, keeping the runtime
//! independent of the ECS and free of any GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Damage category. Code order is fixed so replays sort events identically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageKind {
    Physical,
    Fire,
    Frost,
    Arcane,
    True,
}

impl DamageKind {
    /// Stable wire name used by JSON snapshots and reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Physical => "physical",
            Self::Fire => "fire",
            Self::Frost => "frost",
            Self::Arcane => "arcane",
            Self::True => "true",
        }
    }

    /// Parse a wire name, rejecting anything unknown.
    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "physical" => Ok(Self::Physical),
            "fire" => Ok(Self::Fire),
            "frost" => Ok(Self::Frost),
            "arcane" => Ok(Self::Arcane),
            "true" => Ok(Self::True),
            other => Err(KeystoneError::invalid(format!("unknown damage kind: {other}"))),
        }
    }

    fn code(&self) -> u64 {
        match self {
            Self::Physical => 0,
            Self::Fire => 1,
            Self::Frost => 2,
            Self::Arcane => 3,
            Self::True => 4,
        }
    }
}

/// One queued hit. The sequence breaks ties between identical events.
#[derive(Debug, Clone, PartialEq)]
pub struct DamageEvent {
    pub tick: u64,
    pub source: u64,
    pub target: u64,
    pub kind: DamageKind,
    pub amount: f64,
    pub sequence: u64,
}

impl DamageEvent {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "source": self.source,
            "target": self.target,
            "kind": self.kind.as_str(),
            "amount": self.amount,
            "sequence": self.sequence,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("damage event needs numeric {key}")))
        };
        let integer = |key: &str| -> Result<u64> {
            value.get(key).and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid(format!("damage event needs integer {key}")))
        };
        Ok(Self {
            tick: integer("tick")?,
            source: integer("source")?,
            target: integer("target")?,
            kind: DamageKind::from_str(value.get("kind").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("damage event needs a kind"))?)?,
            amount: number("amount")?,
            sequence: integer("sequence")?,
        })
    }
}

/// Mutable health state for one entity.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthComponent {
    pub current: f64,
    pub max: f64,
    pub shield: f64,
    pub armor_fire: f64,
    pub regen: f64,
    pub alive: bool,
}

impl HealthComponent {
    pub fn to_json(&self) -> Value {
        json!({
            "current": self.current,
            "max": self.max,
            "shield": self.shield,
            "armor_fire": self.armor_fire,
            "regen": self.regen,
            "alive": self.alive,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("health component needs numeric {key}")))
        };
        Ok(Self {
            current: number("current")?,
            max: number("max")?,
            shield: number("shield")?,
            armor_fire: number("armor_fire")?,
            regen: number("regen")?,
            alive: value.get("alive").and_then(Value::as_bool)
                .ok_or_else(|| KeystoneError::invalid("health component needs an alive flag"))?,
        })
    }
}

/// Validated defaults used when registering new entities.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthSettings {
    pub default_max: f64,
    pub regen_rate: f64,
}

impl HealthSettings {
    pub fn new(default_max: f64, regen_rate: f64) -> Result<Self> {
        if !default_max.is_finite() || default_max <= 0.0
            || !regen_rate.is_finite() || regen_rate < 0.0 {
            return Err(KeystoneError::invalid(
                "health settings need a finite positive max and finite non-negative regen"));
        }
        Ok(Self { default_max, regen_rate })
    }

    pub fn to_json(&self) -> Value {
        json!({"default_max": self.default_max, "regen_rate": self.regen_rate})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
        Self::new(number("default_max"), number("regen_rate"))
    }

    pub fn report(&self) -> Value {
        json!({"default_max": self.default_max, "regen_rate": self.regen_rate})
    }
}

/// Validate a hit magnitude: finite and non-negative.
fn valid_damage(amount: f64) -> Result<f64> {
    if !amount.is_finite() || amount < 0.0 {
        return Err(KeystoneError::invalid("damage must be finite and non-negative"));
    }
    Ok(amount)
}

/// Fixed-step health runtime with replayable queued damage.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthRuntime {
    settings: HealthSettings,
    entities: BTreeMap<u64, HealthComponent>,
    pending: Vec<DamageEvent>,
    tick: u64,
    damage_total: f64,
    deaths: u64,
}

impl HealthRuntime {
    pub fn new(settings: HealthSettings) -> Self {
        Self {
            settings,
            entities: BTreeMap::new(),
            pending: Vec::new(),
            tick: 0,
            damage_total: 0.0,
            deaths: 0,
        }
    }

    pub fn settings(&self) -> &HealthSettings { &self.settings }
    pub fn entities(&self) -> &BTreeMap<u64, HealthComponent> { &self.entities }
    pub fn entities_mut(&mut self) -> &mut BTreeMap<u64, HealthComponent> { &mut self.entities }
    pub fn deaths(&self) -> u64 { self.deaths }
    pub fn damage_total(&self) -> f64 { self.damage_total }

    /// Register a live entity at full health; duplicate ids are rejected.
    pub fn register(&mut self, id: u64) -> Result<()> {
        if self.entities.contains_key(&id) {
            return Err(KeystoneError::invalid(format!("entity {id} is already registered")));
        }
        self.entities.insert(id, HealthComponent {
            current: self.settings.default_max,
            max: self.settings.default_max,
            shield: 0.0,
            armor_fire: 0.0,
            regen: self.settings.regen_rate,
            alive: true,
        });
        Ok(())
    }

    /// Sequence numbers are unique within the currently queued batch.
    fn next_sequence(&self) -> u64 {
        self.pending.iter().map(|event| event.sequence).max().unwrap_or(0) + 1
    }

    /// Queue a hit for the next step.
    pub fn queue_damage(
        &mut self, source: u64, target: u64, kind: DamageKind, amount: f64,
    ) -> Result<()> {
        let amount = valid_damage(amount)?;
        self.pending.push(DamageEvent {
            tick: self.tick,
            source,
            target,
            kind,
            amount,
            sequence: self.next_sequence(),
        });
        Ok(())
    }

    /// Apply one hit immediately and return post-shield, post-mitigation damage.
    pub fn apply(
        &mut self, source: u64, target: u64, kind: DamageKind, amount: f64,
    ) -> Result<f64> {
        let amount = valid_damage(amount)?;
        let _ = source;
        let mitigation = if kind == DamageKind::Fire { 0.25 } else { 0.0 };
        let after = amount * (1.0 - mitigation);
        let Some(component) = self.entities.get_mut(&target) else { return Ok(0.0); };
        let absorbed = component.shield.min(after);
        component.shield -= absorbed;
        let applied = after - absorbed;
        component.current = (component.current - applied).max(0.0);
        if component.current == 0.0 && component.alive {
            component.alive = false;
            self.deaths += 1;
        }
        self.damage_total += applied;
        Ok(applied)
    }

    /// Restore health up to max. Healing never resurrects a dead entity.
    pub fn heal(&mut self, id: u64, amount: f64) -> Result<()> {
        if !amount.is_finite() || amount <= 0.0 {
            return Err(KeystoneError::invalid("heal must be finite and positive"));
        }
        let component = self.entities.get_mut(&id)
            .ok_or_else(|| KeystoneError::invalid(format!("entity {id} is not registered")))?;
        component.current = (component.current + amount).min(component.max);
        Ok(())
    }

    /// Apply queued hits in fixed order, regenerate living entities and report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("health step must be positive and finite"));
        }
        let mut events = std::mem::take(&mut self.pending);
        events.sort_by_key(|event| (
            event.tick, event.source, event.target, event.kind.code(), event.sequence,
        ));
        for event in &events {
            self.apply(event.source, event.target, event.kind, event.amount)?;
        }
        for component in self.entities.values_mut() {
            if component.alive {
                component.current = (component.current + component.regen * dt).min(component.max);
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "entities": self.entities.len(),
            "alive": self.entities.values().filter(|component| component.alive).count(),
            "deaths": self.deaths,
            "damage_total": self.damage_total,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "entities": self.entities.iter()
                .map(|(id, component)| json!([id, component.to_json()]))
                .collect::<Vec<_>>(),
            "pending": self.pending.iter().map(DamageEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
            "damage_total": self.damage_total,
            "deaths": self.deaths,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("health snapshot needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid("unsupported health snapshot schema"));
        }
        let settings = HealthSettings::from_json(value.get("settings")
            .ok_or_else(|| KeystoneError::invalid("health snapshot needs settings"))?)?;
        let mut entities = BTreeMap::new();
        for entry in value.get("entities").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("health snapshot needs an entity array"))? {
            let pair = entry.as_array()
                .ok_or_else(|| KeystoneError::invalid("health entity entry must be [id, component]"))?;
            if pair.len() != 2 {
                return Err(KeystoneError::invalid("health entity entry must be [id, component]"));
            }
            let id = pair[0].as_u64()
                .ok_or_else(|| KeystoneError::invalid("health entity needs a u64 id"))?;
            entities.insert(id, HealthComponent::from_json(&pair[1])?);
        }
        let pending = value.get("pending").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("health snapshot needs a pending array"))?
            .iter().map(DamageEvent::from_json).collect::<Result<Vec<_>>>()?;
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("health snapshot needs a tick"))?;
        let damage_total = value.get("damage_total").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("health snapshot needs damage_total"))?;
        let deaths = value.get("deaths").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("health snapshot needs deaths"))?;
        Ok(Self { settings, entities, pending, tick, damage_total, deaths })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_max() {
        assert!(HealthSettings::new(0.0, 1.0).is_err());
        assert!(HealthSettings::new(-1.0, 1.0).is_err());
        assert!(HealthSettings::new(f64::NAN, 1.0).is_err());
        assert!(HealthSettings::new(f64::INFINITY, 1.0).is_err());
        assert!(HealthSettings::new(100.0, -1.0).is_err());
        assert!(HealthSettings::new(100.0, f64::NAN).is_err());
        let settings = HealthSettings::new(100.0, 1.0).unwrap();
        assert_eq!(HealthSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["default_max"], 100.0);
    }

    #[test]
    fn death_is_once() {
        let mut runtime = HealthRuntime::new(HealthSettings::new(100.0, 0.0).unwrap());
        runtime.register(1).unwrap();
        assert!(runtime.register(1).is_err());
        assert!(runtime.queue_damage(2, 1, DamageKind::Physical, -5.0).is_err());
        runtime.apply(2, 1, DamageKind::Physical, 100.0).unwrap();
        assert_eq!(runtime.entities()[&1].current, 0.0);
        assert!(!runtime.entities()[&1].alive);
        assert_eq!(runtime.deaths(), 1);
        runtime.apply(2, 1, DamageKind::True, 50.0).unwrap();
        assert_eq!(runtime.deaths(), 1);
        runtime.heal(1, 20.0).unwrap();
        assert_eq!(runtime.entities()[&1].current, 20.0);
        assert!(!runtime.entities()[&1].alive);
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.entities()[&1].current, 20.0);
        runtime.apply(2, 1, DamageKind::Physical, 50.0).unwrap();
        assert_eq!(runtime.entities()[&1].current, 0.0);
        assert_eq!(runtime.deaths(), 1);
    }
}
