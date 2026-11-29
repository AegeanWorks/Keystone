//! Deterministic status effects with explicit stack policies and JSON replay.
//!
//! Definitions, active instances, derived attributes and events are plain
//! in-memory values, so the same applies and steps replay identically. There
//! is no GPU path and no dependency on another gameplay runtime.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const SCHEMA_VERSION: u32 = 1;
const ACCUM_EPSILON: f64 = 1e-12;

/// How a repeated application interacts with an existing instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackPolicy {
    Refresh,
    Stack,
    Independent,
}

impl StackPolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Refresh => "refresh",
            Self::Stack => "stack",
            Self::Independent => "independent",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "refresh" => Ok(Self::Refresh),
            "stack" => Ok(Self::Stack),
            "independent" => Ok(Self::Independent),
            other => Err(KeystoneError::invalid(format!("unknown stack policy: {other}"))),
        }
    }
}

/// One authored status effect.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusDefinition {
    pub id: String,
    pub attribute: String,
    pub magnitude: f64,
    pub duration: f64,
    pub period: f64,
    pub policy: StackPolicy,
    pub max_stacks: u32,
}

impl StatusDefinition {
    fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            return Err(KeystoneError::invalid("status effect needs a non-blank id"));
        }
        if !self.magnitude.is_finite() || self.magnitude < 0.0 {
            return Err(KeystoneError::invalid(
                "status effect needs a finite, non-negative magnitude"));
        }
        if !self.duration.is_finite() || self.duration <= 0.0 {
            return Err(KeystoneError::invalid("status effect needs a positive duration"));
        }
        if !self.period.is_finite() || self.period <= 0.0 {
            return Err(KeystoneError::invalid("status effect needs a positive period"));
        }
        if self.max_stacks == 0 {
            return Err(KeystoneError::invalid("status effect needs at least one stack"));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "attribute": self.attribute,
            "magnitude": self.magnitude,
            "duration": self.duration,
            "period": self.period,
            "policy": self.policy.as_str(),
            "max_stacks": self.max_stacks,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let definition = Self {
            id: value.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("status effect needs an id"))?
                .to_string(),
            attribute: value.get("attribute").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("status effect needs an attribute"))?
                .to_string(),
            magnitude: value.get("magnitude").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("status effect needs a magnitude"))?,
            duration: value.get("duration").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("status effect needs a duration"))?,
            period: value.get("period").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("status effect needs a period"))?,
            policy: StackPolicy::from_str(value.get("policy").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("status effect needs a policy"))?)?,
            max_stacks: read_u32(value, "max_stacks")?,
        };
        definition.validate()?;
        Ok(definition)
    }
}

/// A live application of an effect on one target.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusInstance {
    pub seq: u64,
    pub effect: String,
    pub target: u64,
    pub stacks: u32,
    pub remaining: f64,
    pub accum: f64,
}

impl StatusInstance {
    pub fn to_json(&self) -> Value {
        json!({
            "seq": self.seq,
            "effect": self.effect,
            "target": self.target,
            "stacks": self.stacks,
            "remaining": self.remaining,
            "accum": self.accum,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let remaining = value.get("remaining").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("status instance needs remaining"))?;
        let accum = value.get("accum").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("status instance needs accum"))?;
        if !remaining.is_finite() || !accum.is_finite() {
            return Err(KeystoneError::invalid("status instance needs finite timers"));
        }
        Ok(Self {
            seq: read_u64(value, "seq")?,
            effect: value.get("effect").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("status instance needs an effect"))?
                .to_string(),
            target: read_u64(value, "target")?,
            stacks: read_u32(value, "stacks")?,
            remaining,
            accum,
        })
    }
}

/// Capacity limits applied at construction, definition and application time.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusSettings {
    pub max_definitions: usize,
    pub max_instances: usize,
    pub max_targets: usize,
}

impl StatusSettings {
    pub fn new(max_definitions: usize, max_instances: usize, max_targets: usize) -> Result<Self> {
        if max_definitions == 0 || max_instances == 0 || max_targets == 0 {
            return Err(KeystoneError::invalid(
                "status settings need non-zero definition, instance and target limits"));
        }
        Ok(Self { max_definitions, max_instances, max_targets })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_definitions": self.max_definitions,
            "max_instances": self.max_instances,
            "max_targets": self.max_targets,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_definitions = read_usize(value, "max_definitions")?;
        let max_instances = read_usize(value, "max_instances")?;
        let max_targets = match value.get("max_targets") {
            Some(_) => read_usize(value, "max_targets")?,
            None => max_instances,
        };
        Self::new(max_definitions, max_instances, max_targets)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_definitions": self.max_definitions,
            "max_instances": self.max_instances,
        })
    }
}

/// An event emitted by a step: a periodic `tick` or an `expired` notice.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusEvent {
    pub tick: u64,
    pub target: u64,
    pub effect: String,
    pub kind: String,
}

impl StatusEvent {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "target": self.target,
            "effect": self.effect,
            "kind": self.kind,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            tick: read_u64(value, "tick")?,
            target: read_u64(value, "target")?,
            effect: value.get("effect").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("status event needs an effect"))?
                .to_string(),
            kind: value.get("kind").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("status event needs a kind"))?
                .to_string(),
        })
    }
}

/// Fixed-step status effect runtime with serialized definitions and state.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusRuntime {
    settings: StatusSettings,
    definitions: BTreeMap<String, StatusDefinition>,
    instances: Vec<StatusInstance>,
    attributes: BTreeMap<u64, BTreeMap<String, f64>>,
    events: Vec<StatusEvent>,
    seq: u64,
    tick: u64,
}

impl StatusRuntime {
    pub fn new(settings: StatusSettings) -> Self {
        Self {
            settings,
            definitions: BTreeMap::new(),
            instances: Vec::new(),
            attributes: BTreeMap::new(),
            events: Vec::new(),
            seq: 0,
            tick: 0,
        }
    }

    pub fn settings(&self) -> &StatusSettings { &self.settings }
    pub fn definitions(&self) -> &BTreeMap<String, StatusDefinition> { &self.definitions }
    pub fn instances(&self) -> &Vec<StatusInstance> { &self.instances }
    pub fn attributes(&self) -> &BTreeMap<u64, BTreeMap<String, f64>> { &self.attributes }
    pub fn events(&self) -> &Vec<StatusEvent> { &self.events }

    /// Register a definition; ids are unique and capacity is checked up front.
    pub fn define(&mut self, def: StatusDefinition) -> Result<()> {
        def.validate()?;
        if self.definitions.contains_key(&def.id) {
            return Err(KeystoneError::invalid(format!("status effect already defined: {}", def.id)));
        }
        if self.definitions.len() >= self.settings.max_definitions {
            return Err(KeystoneError::state("status definition capacity reached"));
        }
        self.definitions.insert(def.id.clone(), def);
        Ok(())
    }

    /// Apply a defined effect to a target according to its stack policy.
    pub fn apply(&mut self, effect: &str, target: u64) -> Result<()> {
        let Some(def) = self.definitions.get(effect).cloned() else {
            return Err(KeystoneError::invalid(format!("unknown status effect: {effect}")));
        };
        let mut targets: BTreeSet<u64> = self.instances.iter().map(|inst| inst.target).collect();
        targets.extend(self.attributes.keys().copied());
        if !targets.contains(&target) && targets.len() >= self.settings.max_targets {
            return Err(KeystoneError::state("status target capacity reached"));
        }

        let existing = self.instances.iter()
            .position(|inst| inst.target == target && inst.effect == effect);
        match def.policy {
            StackPolicy::Refresh => {
                if let Some(index) = existing {
                    let inst = &mut self.instances[index];
                    inst.remaining = def.duration;
                    inst.stacks = 1;
                } else {
                    self.push_instance(effect, target, &def)?;
                }
            }
            StackPolicy::Stack => {
                if let Some(index) = existing {
                    let inst = &mut self.instances[index];
                    inst.stacks = inst.stacks.saturating_add(1).min(def.max_stacks);
                    inst.remaining = def.duration;
                } else {
                    self.push_instance(effect, target, &def)?;
                }
            }
            StackPolicy::Independent => self.push_instance(effect, target, &def)?,
        }
        Ok(())
    }

    fn push_instance(&mut self, effect: &str, target: u64, def: &StatusDefinition) -> Result<()> {
        if self.instances.len() >= self.settings.max_instances {
            return Err(KeystoneError::state("status instance capacity reached"));
        }
        self.seq += 1;
        self.instances.push(StatusInstance {
            seq: self.seq,
            effect: effect.to_string(),
            target,
            stacks: 1,
            remaining: def.duration,
            accum: 0.0,
        });
        Ok(())
    }

    /// Advance every instance by `dt`, emit events and rebuild attributes.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("step needs a finite positive dt"));
        }

        let mut emitted = Vec::new();
        let mut expired = Vec::new();
        for (index, inst) in self.instances.iter_mut().enumerate() {
            let period = self.definitions.get(&inst.effect).map(|def| def.period);
            inst.accum += dt;
            if let Some(period) = period {
                while inst.accum + ACCUM_EPSILON >= period {
                    emitted.push(StatusEvent {
                        tick: self.tick,
                        target: inst.target,
                        effect: inst.effect.clone(),
                        kind: "tick".to_string(),
                    });
                    inst.accum -= period;
                }
            }
            inst.remaining = (inst.remaining - dt).max(0.0);
            if inst.remaining <= 0.0 {
                expired.push(index);
            }
        }
        for index in expired.into_iter().rev() {
            let inst = self.instances.remove(index);
            emitted.push(StatusEvent {
                tick: self.tick,
                target: inst.target,
                effect: inst.effect,
                kind: "expired".to_string(),
            });
        }
        self.events.extend(emitted);
        self.recompute_attributes();
        self.instances.sort_by(|a, b| {
            (a.target, &a.effect, a.seq).cmp(&(b.target, &b.effect, b.seq))
        });
        self.events.sort_by(|a, b| {
            (a.tick, a.target, &a.effect, &a.kind).cmp(&(b.tick, b.target, &b.effect, &b.kind))
        });
        self.tick += 1;
        Ok(self.report())
    }

    fn recompute_attributes(&mut self) {
        let mut attributes: BTreeMap<u64, BTreeMap<String, f64>> = BTreeMap::new();
        for inst in &self.instances {
            if let Some(def) = self.definitions.get(&inst.effect) {
                attributes.entry(inst.target)
                    .or_default()
                    .entry(def.attribute.clone())
                    .and_modify(|value| *value += def.magnitude * inst.stacks as f64)
                    .or_insert(def.magnitude * inst.stacks as f64);
            }
        }
        attributes.retain(|_, values| !values.is_empty());
        self.attributes = attributes;
    }

    fn target_count(&self) -> usize {
        let mut targets: BTreeSet<u64> = self.instances.iter().map(|inst| inst.target).collect();
        targets.extend(self.attributes.keys().copied());
        targets.len()
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "definitions": self.definitions.len(),
            "instances": self.instances.len(),
            "events": self.events.len(),
            "targets": self.target_count(),
        })
    }

    pub fn to_json(&self) -> Value {
        let attributes: BTreeMap<String, BTreeMap<String, Value>> = self.attributes.iter()
            .map(|(target, values)| (
                target.to_string(),
                values.iter().map(|(name, value)| (name.clone(), json!(value))).collect(),
            ))
            .collect();
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "definitions": self.definitions.values()
                .map(StatusDefinition::to_json).collect::<Vec<_>>(),
            "instances": self.instances.iter()
                .map(StatusInstance::to_json).collect::<Vec<_>>(),
            "attributes": attributes,
            "events": self.events.iter()
                .map(StatusEvent::to_json).collect::<Vec<_>>(),
            "seq": self.seq,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("status state needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid(format!("unsupported status schema: {schema}")));
        }
        let settings = StatusSettings::from_json(value.get("settings")
            .ok_or_else(|| KeystoneError::invalid("status state needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let definitions = value.get("definitions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("status definitions must be an array"))?;
        for entry in definitions {
            let def = StatusDefinition::from_json(entry)?;
            runtime.definitions.insert(def.id.clone(), def);
        }
        let instances = value.get("instances").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("status instances must be an array"))?;
        for entry in instances {
            runtime.instances.push(StatusInstance::from_json(entry)?);
        }
        let events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("status events must be an array"))?;
        for entry in events {
            runtime.events.push(StatusEvent::from_json(entry)?);
        }
        if let Some(attributes) = value.get("attributes").and_then(Value::as_object) {
            for (target, values) in attributes {
                let target = target.parse::<u64>().map_err(|_|
                    KeystoneError::invalid("status attribute target must be numeric"))?;
                let values = values.as_object()
                    .ok_or_else(|| KeystoneError::invalid("status attributes must be objects"))?;
                let mut restored = BTreeMap::new();
                for (name, amount) in values {
                    let amount = amount.as_f64()
                        .ok_or_else(|| KeystoneError::invalid("status attribute must be numeric"))?;
                    restored.insert(name.clone(), amount);
                }
                runtime.attributes.insert(target, restored);
            }
        }
        runtime.seq = read_u64(value, "seq")?;
        runtime.tick = read_u64(value, "tick")?;
        Ok(runtime)
    }
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("status state needs a numeric {key}")))
}

fn read_u32(value: &Value, key: &str) -> Result<u32> {
    let number = read_u64(value, key)?;
    if number > u32::MAX as u64 {
        return Err(KeystoneError::invalid(format!("status {key} must fit a u32")));
    }
    Ok(number as u32)
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    let number = read_u64(value, key)?;
    if number > usize::MAX as u64 {
        return Err(KeystoneError::invalid(format!("status {key} exceeds usize range")));
    }
    Ok(number as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(StatusSettings::new(0, 1, 1).is_err());
        assert!(StatusSettings::new(1, 0, 1).is_err());
        assert!(StatusSettings::new(1, 1, 0).is_err());
        let settings = StatusSettings::new(2, 4, 2).unwrap();
        assert_eq!(StatusSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn apply_rejects_unknown_effect() {
        let mut runtime = StatusRuntime::new(StatusSettings::new(2, 4, 2).unwrap());
        assert!(runtime.apply("buff", 1).is_err());
        runtime.define(StatusDefinition {
            id: "buff".to_string(),
            attribute: "power".to_string(),
            magnitude: 2.0,
            duration: 1.0,
            period: 0.25,
            policy: StackPolicy::Stack,
            max_stacks: 3,
        }).unwrap();
        assert!(runtime.apply("missing", 1).is_err());
        assert!(runtime.apply("buff", 1).is_ok());
    }
}
